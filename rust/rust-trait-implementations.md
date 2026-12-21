# Rust Trait Implementations, In Depth

Every complete program here (the `@@` sections) was compiled and run with Rust 1.97.1, edition 2021, using only the standard library. The compiler errors are real, trimmed output. Short fragments are illustrations.

## Contents
1. Mental model
2. Anatomy of an implementation
3. Bounds and generics
4. Static and dynamic dispatch
5. Associated types, supertraits, conditional and blanket impls
6. The rules: coherence, orphan, overlap
7. Derive and the standard traits
8. Names that collide, sealed traits, closures
9. Traits and async
10. Real-world design
11. Reading "Implementations" on docs.rs
12. Errors, mistakes, decisions, practice

---

## 1. Mental model

Three separate things:

```text
   DATA                 ABILITY                 CONNECTION
 struct Email         trait Notifier        impl Notifier for Email
 "what it holds"      "what can be done"    "here is how Email does it"

   +-------+          +------------+
   | Email |<---------|    impl    |-------->| Notifier |
   +-------+          +------------+         +----------+
```

A trait is a **contract**. An `impl` is one type **signing** it. Code that asks for the contract works with every signer, including types written later.

```text
                 fn alert(n: &impl Notifier)
                              |
             +----------------+----------------+
             v                v                v
           Email             Sms        (your future type)
```

Rust has no class inheritance. You share behaviour with traits and reuse data by putting one struct inside another.

## 2. Anatomy of an implementation

```rust
trait Notifier {
    const CHANNEL: &'static str;                 // associated constant
    fn address(&self) -> String;                 // required method
    fn send(&self, msg: &str) -> String {        // provided (default) method
        format!("[{}] to {}: {msg}", Self::CHANNEL, self.address())
    }
}

struct Email { to: String }
struct Sms { phone: String }

impl Notifier for Email {
    const CHANNEL: &'static str = "email";
    fn address(&self) -> String { self.to.clone() }
}

impl Notifier for Sms {
    const CHANNEL: &'static str = "sms";
    fn address(&self) -> String { self.phone.clone() }
    fn send(&self, msg: &str) -> String {        // override the default
        let short: String = msg.chars().take(10).collect();
        format!("[{}] to {}: {short}", Self::CHANNEL, self.phone)
    }
}

fn main() {
    let e = Email { to: "asha@example.com".into() };
    let s = Sms { phone: "+91-00000".into() };
    println!("{}", e.send("Your order has shipped"));
    println!("{}", s.send("Your order has shipped"));
}
```

Output:

```text
[email] to asha@example.com: Your order has shipped
[sms] to +91-00000: Your order
```

| Item | Meaning | Must the implementor write it? |
|---|---|---|
| required method (`address`) | no body in the trait | yes |
| provided method (`send`) | has a default body | no, may override |
| associated constant (`CHANNEL`) | a value per type | yes, unless it has a default |
| associated type | a type per implementation | yes |
| associated function (no `self`) | called as `Type::name()` | same rules as methods |

`Self` means "the type currently implementing". The receiver says what the method does with the value:

```text
 &self       look        caller keeps it
 &mut self   change      caller keeps it, exclusive access
 self        consume     caller gives it up (unless Copy)
```

There are two kinds of `impl`:

```rust
impl Email { fn domain(&self) {} }              // inherent: Email's own methods
impl Notifier for Email { /* contract items */ } // trait implementation
```

Trait methods can be called only when the trait is **in scope** (`use path::Notifier;`). A trait impl cannot add methods the trait doesn't declare, and its items take no `pub`.

## 3. Bounds and generics

These say nearly the same thing:

```rust
fn a(n: &impl Notifier) {}
fn b<N: Notifier>(n: &N) {}
fn c<N>(n: &N) where N: Notifier {}
```

Use the named `N` when two arguments must be the **same** type:

```text
 fn f(a: impl T, b: impl T)     a and b may differ
 fn f<X: T>(a: X, b: X)         a and b must match
```

A bound works in both directions:

```text
 caller  ---- must supply a type with the ability ---->  function
 caller  <--- may use ONLY the bounded abilities  -----  function body
```

Inside `b`, you can't use `N`'s fields, only what `Notifier` promises. Combine bounds with `+`.

## 4. Static and dynamic dispatch

```rust
trait Shape {
    fn area(&self) -> f64;
}
struct Square(f64);
struct Circle(f64);
impl Shape for Square { fn area(&self) -> f64 { self.0 * self.0 } }
impl Shape for Circle { fn area(&self) -> f64 { 3.14159 * self.0 * self.0 } }

// Static dispatch: one compiled copy per concrete type.
fn print_area(s: &impl Shape) { println!("area = {:.2}", s.area()); }

// Dynamic dispatch: one copy, method looked up at runtime.
fn total(shapes: &[Box<dyn Shape>]) -> f64 { shapes.iter().map(|s| s.area()).sum() }

// Return position `impl Trait`: ONE hidden concrete type.
fn unit() -> impl Shape { Square(1.0) }

fn main() {
    print_area(&Square(2.0));
    print_area(&unit());
    let all: Vec<Box<dyn Shape>> = vec![Box::new(Square(2.0)), Box::new(Circle(1.0))];
    println!("total = {:.2}", total(&all));
}
```

Output:

```text
area = 4.00
area = 1.00
total = 7.14
```

**Static** (generics, `impl Trait`): the compiler makes a copy for each type. This is called monomorphization.

```text
 source:  print_area<S: Shape>
                 |  compiler
        +--------+---------+
        v                  v
 print_area_Square   print_area_Circle     (direct calls, can be inlined)
```

**Dynamic** (`dyn Trait`): the pointer is "fat", holding two addresses.

```text
 Box<dyn Shape>
 +-----------+-------------+
 | data ptr  | vtable ptr  |
 +-----+-----+------+------+
       |            |
       v            v
   +--------+   +-------------------------+
   | 2.0    |   | drop / size / align     |
   | Square |   | area -> Square::area    |
   +--------+   +-------------------------+
```

| | Static | Dynamic |
|---|---|---|
| Speed | direct call | one indirect call |
| Binary size | grows with each type | one copy |
| Mixed types in one `Vec` | no | yes |
| Chosen | at compile time | at runtime |

Start with static. Use `dyn` when you need a mixed collection or must choose the type at runtime.

`impl Trait` as a **return** type means one hidden type. Returning `Square` in one branch and `Circle` in another won't compile; use `Box<dyn Shape>` or an enum.

### Dyn compatibility

To build a vtable, every callable method must make sense without knowing the concrete type. Common blockers: returning `Self`, generic methods, `async fn`, associated constants, and requiring `Self: Sized` on the trait. You can exclude one method from `dyn` use with `where Self: Sized`.

## 5. Associated types, supertraits, conditional and blanket impls

```rust
use std::fmt::Display;

// Associated type: each implementor picks exactly one `Item`.
trait Source {
    type Item;
    fn next_item(&mut self) -> Option<Self::Item>;
}
struct Countdown(u32);
impl Source for Countdown {
    type Item = u32;
    fn next_item(&mut self) -> Option<u32> {
        if self.0 == 0 { return None; }
        self.0 -= 1;
        Some(self.0 + 1)
    }
}

// Generic trait: one type can implement it many times.
trait Convert<T> { fn convert(&self) -> T; }
struct Celsius(f64);
impl Convert<f64> for Celsius { fn convert(&self) -> f64 { self.0 * 9.0 / 5.0 + 32.0 } }
impl Convert<String> for Celsius { fn convert(&self) -> String { format!("{} C", self.0) } }

// Supertrait: every Report must also be Display.
trait Report: Display {
    fn print(&self) { println!("REPORT: {self}"); }
}

// Conditional implementation.
struct Wrapper<T>(T);
impl<T: Display> Display for Wrapper<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "<{}>", self.0)
    }
}
impl<T: Display> Report for Wrapper<T> {}

// Extension trait + blanket implementation.
trait Shout { fn shout(&self) -> String; }
impl<T: Display + ?Sized> Shout for T {
    fn shout(&self) -> String { self.to_string().to_uppercase() }
}

fn drain<S: Source>(mut s: S) -> Vec<S::Item> {
    let mut out = Vec::new();
    while let Some(x) = s.next_item() { out.push(x); }
    out
}

fn main() {
    println!("{:?}", drain(Countdown(3)));
    let f: f64 = Celsius(100.0).convert();
    let s: String = Celsius(100.0).convert();
    println!("{f} / {s}");
    Wrapper(42).print();
    println!("{}", "hello".shout());
}
```

Output:

```text
[3, 2, 1]
212 / 100 C
REPORT: <42>
HELLO
```

### Associated type or generic parameter?

```text
 trait Source { type Item; }      one impl per type    Countdown -> u32
 trait Convert<T> {}              many impls per type  Celsius -> f64
                                                       Celsius -> String
```

Ask: "Can one type sensibly do this in several ways?" Yes means generic parameter. No means associated type. With generics you may need to state the type (`let f: f64 = ...`).

### Supertraits

```text
 trait Report: Display      "to be a Report, first be Display"
        Display  <-- required by --  Report
```

This is a requirement, not inheritance. It lets `Report`'s default methods use `{self}`.

### Conditional implementation

`impl<T: Display> Display for Wrapper<T>` means: the wrapper is printable **only when its content is**.

```text
 Wrapper<i32>       i32: Display     -> Wrapper<i32>: Display      yes
 Wrapper<Vec<i32>>  Vec: no Display  -> not Display                no
```

### Blanket implementation and extension trait

`impl<T: Display + ?Sized> Shout for T` gives `shout` to **every** printable type. This is how `to_string()` exists: the standard library implements `ToString` for all `T: Display`. Adding your own trait to other people's types is the *extension trait* pattern.

`?Sized` drops the default requirement that `T` has a size known at compile time, so `str` and `dyn Trait` qualify.

## 6. The rules: coherence, orphan, overlap

Rust guarantees **at most one** implementation of a trait for a type. That guarantee is called coherence.

### Orphan rule

```text
                 | your type      | foreign type
 ----------------+----------------+----------------------
  your trait     |  allowed       |  allowed
  foreign trait  |  allowed       |  NOT allowed
```

(This is the simplified form. Generic parameters such as `From<MyType> for Vec<i32>` have extra allowances.)

```text
error[E0117]: only traits defined in the current crate can be implemented for types defined outside of the crate
 --> orphan.rs:1:1
  |
1 | impl std::fmt::Display for Vec<i32> {
  | ^^^^^^^^^^^^^^^^^^^^^^^^^^^--------
  |                            |
  |                            `Vec` is not defined in the current crate
  |
  = note: impl doesn't have any local type before any uncovered type parameters
  = note: for more information see https://doc.rust-lang.org/reference/items/implementations.html#orphan-rules
  = note: define and implement a trait or new type instead

```

Fix with a newtype: `struct List(Vec<i32>);`, then implement `Display` for `List`. The wrapper doesn't get `Vec`'s methods automatically.

### No overlap

```text
error[E0119]: conflicting implementations of trait `Hello` for type `i32`
 --> overlap.rs:3:1
  |
2 | impl<T: std::fmt::Display> Hello for T { fn hi(&self) {} }
  | -------------------------------------- first implementation here
3 | impl Hello for i32 { fn hi(&self) {} }
  | ^^^^^^^^^^^^^^^^^^ conflicting implementation for `i32`

```

`i32` is already `Display`, so the blanket impl covers it. Stable Rust has no specialization to say "use the more specific one".

### All required items

```text
error[E0046]: not all trait items implemented, missing: `name`
 --> missing.rs:3:1
  |
1 | trait Area { fn area(&self) -> f64; fn name(&self) -> String; }
  |                                     ------------------------- `name` from trait
2 | struct S;
3 | impl Area for S { fn area(&self) -> f64 { 1.0 } }
  | ^^^^^^^^^^^^^^^ missing `name` in implementation

```

### Not dyn compatible

```text
error[E0038]: the trait `Dup` is not dyn compatible
 --> dynbad.rs:2:11
  |
2 | fn f(_x: &dyn Dup) {}
  |           ^^^^^^^ `Dup` is not dyn compatible
  |
note: for a trait to be dyn compatible it needs to allow building a vtable
      for more information, visit <https://doc.rust-lang.org/reference/items/traits.html#dyn-compatibility>
 --> dynbad.rs:1:30
  |
1 | trait Dup { fn dup(&self) -> Self; }
  |       ---                    ^^^^ ...because method `dup` references the `Self` type in its return type
  |       |
  |       this trait is not dyn compatible...
  = help: consider moving `dup` to another trait

```

## 7. Derive and the standard traits

`#[derive(...)]` writes the obvious implementation for you, field by field. Each field must implement the trait too.

```rust
use std::collections::{BTreeSet, HashMap};
use std::error::Error;
use std::fmt;
use std::ops::Add;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Money { paise: u64 }

impl fmt::Display for Money {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Rs {}.{:02}", self.paise / 100, self.paise % 100)
    }
}
impl Add for Money {
    type Output = Money;
    fn add(self, o: Money) -> Money { Money { paise: self.paise + o.paise } }
}
impl std::iter::Sum for Money {
    fn sum<I: Iterator<Item = Money>>(it: I) -> Money { it.fold(Money::default(), Add::add) }
}

#[derive(Debug)]
enum ParseMoneyError { NotANumber(std::num::ParseIntError), TooLarge }
impl fmt::Display for ParseMoneyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotANumber(e) => write!(f, "not a number: {e}"),
            Self::TooLarge => write!(f, "amount too large"),
        }
    }
}
impl Error for ParseMoneyError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self { Self::NotANumber(e) => Some(e), Self::TooLarge => None }
    }
}
impl From<std::num::ParseIntError> for ParseMoneyError {
    fn from(e: std::num::ParseIntError) -> Self { Self::NotANumber(e) }
}
impl FromStr for Money {
    type Err = ParseMoneyError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let rupees: u64 = s.trim().parse()?;          // `?` uses From
        let paise = rupees.checked_mul(100).ok_or(ParseMoneyError::TooLarge)?;
        Ok(Money { paise })
    }
}

struct Cart { items: Vec<Money> }
impl<'a> IntoIterator for &'a Cart {
    type Item = &'a Money;
    type IntoIter = std::slice::Iter<'a, Money>;
    fn into_iter(self) -> Self::IntoIter { self.items.iter() }
}

struct Countdown(u32);
impl Iterator for Countdown {
    type Item = u32;
    fn next(&mut self) -> Option<u32> {
        let n = self.0;
        self.0 = n.checked_sub(1)?;
        Some(n)
    }
}

struct Guard(&'static str);
impl Drop for Guard { fn drop(&mut self) { println!("closing {}", self.0); } }

fn main() -> Result<(), Box<dyn Error>> {
    let _g = Guard("session");
    let cart = Cart { items: vec!["250".parse()?, "99".parse()?] };
    for m in &cart { println!("item {m}"); }
    let total: Money = cart.items.iter().copied().sum();
    println!("total {total}");

    let mut seen = HashMap::new();                 // needs Eq + Hash
    seen.insert(total, "paid");
    let sorted: BTreeSet<Money> = cart.items.iter().copied().collect(); // needs Ord
    println!("{seen:?}");
    println!("cheapest {:?}", sorted.first());
    println!("{:?}", Countdown(5).filter(|n| n % 2 == 1).collect::<Vec<_>>());
    println!("error: {}", "abc".parse::<Money>().unwrap_err());
    Ok(())
}
```

Output:

```text
item Rs 250.00
item Rs 99.00
total Rs 349.00
{Money { paise: 34900 }: "paid"}
cheapest Some(Money { paise: 9900 })
[5, 3, 1]
error: not a number: invalid digit found in string
closing session
```

| Trait | Gives you | Derive? | Watch out |
|---|---|---|---|
| `Debug` | `{:?}` | yes | don't print secrets |
| `Display` | `{}`, `to_string` | no | user-facing format |
| `Clone` | `.clone()` | yes | may be expensive |
| `Copy` | implicit copy | yes | all fields `Copy`, no `Drop` |
| `Default` | `::default()` | yes | enum needs `#[default]` variant |
| `PartialEq`, `Eq` | `==` | yes | floats aren't `Eq` |
| `Hash` | map keys | yes | equal values must hash equally |
| `PartialOrd`, `Ord` | `<`, sorting | yes | derived order follows field order |
| `From` / `Into` | conversion | no | implement `From`, get `Into` |
| `TryFrom` / `FromStr` | fallible conversion | no | `FromStr` powers `.parse()` |
| `Iterator` | `map`, `filter`, ... | no | write `next` only |
| `IntoIterator` | `for` loops | no | owned, `&`, `&mut` are separate |
| `Add` and friends | operators | no | keep meaning obvious |
| `Error` | error interop | no | needs `Debug + Display` |
| `Drop` | cleanup | no | you don't call it directly |
| `Deref` | auto-forwarding | no | meant for smart pointers |
| `AsRef` / `Borrow` | borrowed views | no | `Borrow` must keep `Eq`/`Hash` behaviour |
| `Send` / `Sync` | thread safety | automatic | manual impl is `unsafe` |

Operators are traits:

```text
 a + b   ->  Add::add(a, b)
 a == b  ->  PartialEq::eq(&a, &b)
 for x in v  ->  IntoIterator::into_iter(v), then next() repeatedly
 value?  ->  on Err, converts the error with From, then returns
```

The last line of the output, `closing session`, is `Drop` running as `_g` leaves scope.

## 8. Names that collide, sealed traits, closures

```rust
// Same method name from two traits.
trait Pilot { fn fly(&self) -> &'static str; fn name() -> &'static str; }
trait Wizard { fn fly(&self) -> &'static str; }
struct Human;
impl Pilot for Human { fn fly(&self) -> &'static str { "captain speaking" } fn name() -> &'static str { "pilot" } }
impl Wizard for Human { fn fly(&self) -> &'static str { "up!" } }

// Sealed trait: outsiders can use it but cannot implement it.
mod db {
    mod private { pub trait Sealed {} }
    pub trait Driver: private::Sealed { fn name(&self) -> &'static str; }
    pub struct Pg;
    impl private::Sealed for Pg {}
    impl Driver for Pg { fn name(&self) -> &'static str { "postgres" } }
}

// Closures implement Fn / FnMut / FnOnce.
fn call_fn(f: impl Fn() -> usize) -> usize { f() + f() }
fn call_mut(mut f: impl FnMut()) { f(); f(); }
fn call_once(f: impl FnOnce() -> String) -> String { f() }

fn main() {
    let h = Human;
    println!("{} | {}", Pilot::fly(&h), Wizard::fly(&h));
    println!("{}", <Human as Pilot>::name());

    use db::Driver;
    println!("{}", db::Pg.name());

    let text = String::from("abc");
    println!("{}", call_fn(|| text.len()));     // reads
    let mut n = 0;
    call_mut(|| n += 1);                        // mutates
    println!("{n}");
    println!("{}", call_once(move || text));    // gives away
}
```

Output:

```text
captain speaking | up!
pilot
postgres
6
2
abc
```

- When two traits share a method name, say which: `Pilot::fly(&h)`. Without a `self` argument, use the full form `<Human as Pilot>::name()`.
- If a type has an inherent method with the same name, `value.method()` picks the inherent one.
- A **sealed trait** requires a private supertrait, so only your crate can implement it. You can then add methods without breaking others. Libraries use this often.
- Closures implement traits automatically:

```text
 FnOnce   can be called once      (every closure)
   ^
 FnMut    can be called repeatedly, may mutate
   ^
 Fn       can be called repeatedly, only reads

 Accept the weakest one you need: FnOnce accepts the most closures.
```

## 9. Traits and async

```rust
use std::future::Future;
use std::pin::Pin;

// `async fn` in traits: fine with generics, not usable as `dyn`.
trait Fetch {
    async fn fetch(&self, id: u64) -> String;
}

// To use `dyn`, return a boxed future yourself.
trait DynFetch {
    fn fetch<'a>(&'a self, id: u64) -> Pin<Box<dyn Future<Output = String> + Send + 'a>>;
}

struct Fake;
impl Fetch for Fake {
    async fn fetch(&self, id: u64) -> String { format!("user-{id}") }
}
impl DynFetch for Fake {
    fn fetch<'a>(&'a self, id: u64) -> Pin<Box<dyn Future<Output = String> + Send + 'a>> {
        Box::pin(async move { format!("boxed-user-{id}") })
    }
}

async fn greet<F: Fetch>(f: &F) -> String { format!("hi {}", f.fetch(7).await) }

fn main() {
    // Tiny executor, enough for futures that never wait.
    fn run<T>(f: impl Future<Output = T>) -> T {
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        let mut f = std::pin::pin!(f);
        loop { if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) { return v; } }
    }
    println!("{}", run(greet(&Fake)));
    let d: Box<dyn DynFetch> = Box::new(Fake);
    println!("{}", run(d.fetch(7)));
}
```

Output:

```text
hi user-7
boxed-user-7
```

`async fn` in traits is stable since Rust 1.75, with two limits: such a trait can't be used as `dyn`, and you can't easily require the returned future to be `Send` at the use site, which matters for multithreaded spawning. For a public trait, you may write `fn f(&self) -> impl Future<Output = T> + Send;`. The `async-trait` crate is a common way to get boxed futures without writing them by hand. The tiny `run` function is only for this demo; real programs use a runtime such as Tokio.

## 10. Real-world design

Business rules ask for abilities, not for a particular database or payment company.

```text
              +---------------------------+
              |   Checkout (rules only)   |
              +------+-------------+------+
                     | needs       | needs
                     v             v
              <<OrderRepo>>    <<Gateway>>
               ^        ^        ^      ^
               |        |        |      |
         MemoryRepo  (Postgres) Limit  (real provider)
                       later    Gateway    later
```

The items in brackets are not written here.

```rust
use std::collections::HashMap;
use std::fmt;

#[derive(Debug, Clone, PartialEq)]
struct Order { id: u64, paise: u64, paid: bool }

#[derive(Debug, PartialEq)]
enum PayError { NotFound, AlreadyPaid, Declined(String) }

impl fmt::Display for PayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => f.write_str("order not found"),
            Self::AlreadyPaid => f.write_str("order already paid"),
            Self::Declined(why) => write!(f, "payment declined: {why}"),
        }
    }
}
impl std::error::Error for PayError {}

// The "ports": what the business logic needs, not how it is done.
trait OrderRepo {
    fn find(&self, id: u64) -> Option<Order>;
    fn save(&mut self, order: Order);
}
trait Gateway {
    fn charge(&self, paise: u64) -> Result<(), PayError>;
}

#[derive(Default)]
struct MemoryRepo { rows: HashMap<u64, Order> }
impl OrderRepo for MemoryRepo {
    fn find(&self, id: u64) -> Option<Order> { self.rows.get(&id).cloned() }
    fn save(&mut self, o: Order) { self.rows.insert(o.id, o); }
}

struct LimitGateway { limit: u64 }
impl Gateway for LimitGateway {
    fn charge(&self, paise: u64) -> Result<(), PayError> {
        if paise > self.limit { return Err(PayError::Declined("over limit".into())); }
        Ok(())
    }
}

// Business logic depends only on traits.
struct Checkout<R: OrderRepo> { repo: R, gateway: Box<dyn Gateway> }

impl<R: OrderRepo> Checkout<R> {
    fn pay(&mut self, id: u64) -> Result<(), PayError> {
        let mut order = self.repo.find(id).ok_or(PayError::NotFound)?;
        if order.paid { return Err(PayError::AlreadyPaid); }
        self.gateway.charge(order.paise)?;
        order.paid = true;
        self.repo.save(order);
        Ok(())
    }
}

fn setup() -> Checkout<MemoryRepo> {
    let mut repo = MemoryRepo::default();
    repo.save(Order { id: 1, paise: 500, paid: false });
    repo.save(Order { id: 2, paise: 9_000, paid: false });
    Checkout { repo, gateway: Box::new(LimitGateway { limit: 1_000 }) }
}

fn main() {
    let mut c = setup();
    for id in [1, 1, 2, 3] {
        match c.pay(id) {
            Ok(()) => println!("order {id}: paid"),
            Err(e) => println!("order {id}: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn declined_order_stays_unpaid() {
        let mut c = setup();
        assert!(c.pay(2).is_err());
        assert!(!c.repo.find(2).unwrap().paid);
    }
}
```

Output:

```text
order 1: paid
order 1: order already paid
order 2: payment declined: over limit
order 3: order not found
```

The same file has a test, run with `rustc --edition 2021 --test`. It passed.

Design notes:

- `Checkout<R: OrderRepo>` uses a generic; `gateway` uses `Box<dyn Gateway>` so it can be chosen from configuration. Both are shown on purpose.
- Keep traits small. One ability each is easier to implement and fake.
- Don't create a trait for a single type "just in case".
- This is a teaching model. A real payment system must also handle concurrent requests, idempotency, and a crash between charging and saving.

## 11. Reading "Implementations" on docs.rs

```text
 Struct page
 |-- Implementations         inherent methods: always callable
 |-- Trait Implementations   what this type signed up for
 |-- Auto Trait Impls        Send, Sync, Unpin... inferred by compiler
 +-- Blanket Impls           free abilities (Into, ToString...)

 Trait page
 |-- Required Methods        what you must write
 |-- Provided Methods        what you get free
 |-- Dyn Compatibility       can it be `dyn`?
 |-- Implementors            types that have it
 +-- Implementations on Foreign Types
```

Procedure when you see `fn f<T: SomeTrait>(x: T)`:

```text
 open SomeTrait -> is my type under Implementors?
     yes -> pass it
     no  -> can I derive it?  yes -> #[derive]
                              no  -> is the trait or type mine?
                                        yes -> write the impl
                                        no  -> newtype
```

Also check whether a feature flag enables an implementation (for example, database support for date or UUID types).

## 12. Errors, mistakes, decisions, practice

| Code | Meaning | First thing to try |
|---|---|---|
| E0277 | bound not satisfied | derive or implement; check which type is missing it |
| E0599 | method not found | import the trait; check its bounds |
| E0046 | missing items | add them |
| E0117 | orphan rule | newtype or own trait |
| E0119 | overlapping impls | remove one or narrow the bound |
| E0038 | not dyn compatible | use generics or split the trait |

Run `rustc --explain E0277` for any code.

```text
 Need shared behaviour?
   no  -> inherent impl
   yes -> fixed set of variants you control? -> enum + match may be simpler
          otherwise -> trait
                         |
                         mixed types at runtime?  yes -> dyn
                                                  no  -> generics
```

Practice, in this order:

1. Add a `Push` notifier to Part 2.
2. Add `Triangle` to Part 4 without changing `total`.
3. Implement `Sub` for `Money`. Decide what happens below zero.
4. Implement `TryFrom<i64>` for `Money`.
5. Write a `Gateway` that always fails and test that the order stays unpaid.

**The one-line model:** a trait says *what*, an impl says *how for this type*, a bound says *who is allowed in*.

This covers what you'll meet in everyday Rust. Advanced topics such as generic associated types, higher-ranked bounds, `unsafe` traits and procedural derive macros are only mentioned or left out.

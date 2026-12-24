# From Requirements to Types: How Rust Library Authors Design APIs

Blocks marked `rust` are standalone programs using only the standard library. Blocks marked `rust,ignore` are fragments for illustration. Memory diagrams assume a 64-bit target; exact layouts of most Rust types are not guaranteed by the language.

## Contents
1. The core mental model
2. The design method
3. Ownership, borrowing, lifetimes
4. Data types and memory layout
5. Traits, generics, dispatch
6. Associated types, GATs, higher-ranked bounds
7. Thread safety and `'static`
8. Closures
9. Async internals
10. Error design
11. Type-level design patterns
12. Coherence, variance, API evolution
13. Data structure and algorithm internals
14. How the compiler checks your bounds
15. Case study: building a mini server framework
16. Reading signatures and errors
17. Exercises with solutions

---

## 1. The core mental model

A **type** is a set of allowed values. A **trait** is a set of abilities. A **bound** is a demand: "I accept any type that has these abilities." A signature is a contract checked in both directions:

```text
            CALLER                              LIBRARY BODY
   +------------------------+           +---------------------------+
   | must PROVE the bounds  |  ------>  | may ASSUME the bounds     |
   | may rely on the return |  <------  | must PRODUCE the return   |
   +------------------------+           +---------------------------+
```

Every bound costs the caller something and buys the body something. A bound that buys nothing should usually be removed.

## 2. The design method

```text
 requirement
     |
     v
 invariants        "what must never happen?"
     |
     v
 concrete code     one type, no generics
     |
     v
 variation points  "what will users need to swap?"
     |
     v
 traits + generics
     |
     v
 bounds            added as the body needs them
     |
     v
 ergonomics        aliases, builders, defaults, good errors
```

Worked example: "Run jobs in the order submitted. Users define jobs. Reject work when full."

| Sentence | Question | Design decision |
|---|---|---|
| in the order submitted | which structure? | FIFO queue (`VecDeque`) |
| users define jobs | what varies? | `trait Job` |
| reject when full | can it fail? | `Result` return |
| rejected job is not lost | who owns it then? | give it back in `Err` |

```rust
use std::collections::VecDeque;

trait Job { fn run(self); }

struct Queue<J> { items: VecDeque<J>, cap: usize }

impl<J: Job> Queue<J> {
    fn new(cap: usize) -> Self { Queue { items: VecDeque::new(), cap } }
    fn submit(&mut self, job: J) -> Result<(), J> {
        if self.items.len() >= self.cap { return Err(job); }
        self.items.push_back(job);
        Ok(())
    }
    fn run_all(&mut self) {
        while let Some(j) = self.items.pop_front() { j.run(); }
    }
}

struct Print(u32);
impl Job for Print { fn run(self) { println!("job {}", self.0); } }

fn main() {
    let mut q = Queue::new(1);
    assert!(q.submit(Print(1)).is_ok());
    assert!(q.submit(Print(2)).is_err());
    q.run_all();
}
```

`run(self)` consumes the job, so running it twice is a compile error. That is an invariant held by a type.

Limit of this design: one `Queue<J>` holds one job type. Section 5 shows how to mix types.

## 3. Ownership, borrowing, lifetimes

Each value has one owner and is dropped when the owner goes away.

| Parameter | Meaning | Choose when |
|---|---|---|
| `T` | I take it | storing it, or sending it to a task |
| `&T` | I read it | inspecting |
| `&mut T` | I change it, exclusively | updating in place |

```text
 STACK                      HEAP
 s: String
 +----------+
 | ptr  ----+------------>  [h][e][l][l][o][ ][ ][ ]
 | cap = 8  |
 | len = 5  |
 +----------+
 r: &str = &s[1..4]
 +----------+
 | ptr  ----+------------>      ^ points at 'e'
 | len = 3  |
 +----------+
```

A lifetime parameter does not extend how long anything lives. It only records which borrows are connected.

```rust
// The result borrows from `text`, not from `sep`.
fn head<'t>(text: &'t str, sep: &str) -> &'t str {
    text.split(sep).next().unwrap_or("")
}

fn main() {
    let text = String::from("a=b");
    let h;
    {
        let sep = String::from("=");
        h = head(&text, &sep);
    }
    assert_eq!(h, "a");
}
```

**Design rule:** return owned data unless borrowing is measurably worthwhile, because a lifetime on a struct spreads to everything that holds it.

## 4. Data types and memory layout

A `struct` is "A **and** B". An `enum` is "A **or** B". Use enums to make illegal states impossible.

```rust,ignore
// Bad: allows connected == false with a socket present.
struct Conn { connected: bool, socket: Option<Socket> }
// Good: only the two real states exist.
enum Conn { Disconnected, Connected(Socket) }
```

```text
 enum Msg { Quit, Move{x:i32,y:i32}, Text(String) }

 Quit:  [tag=0 | unused..................]
 Move:  [tag=1 | x:i32 | y:i32 | unused..]
 Text:  [tag=2 | ptr | cap | len ........]
         the size is that of the largest variant, plus any tag
```

The compiler can hide the tag in an impossible bit pattern (a *niche*):

```rust
use std::mem::size_of;
fn main() {
    // A Box is never null, so null can mean None.
    assert_eq!(size_of::<Option<Box<u8>>>(), size_of::<Box<u8>>());
}
```

A **zero-sized type** such as `struct Marker;` carries meaning at compile time and takes no memory.

## 5. Traits, generics, dispatch

### 5.1 Static dispatch

`fn f<T: Area>(x: &T)` is compiled once per concrete `T` (**monomorphization**).

```text
 source:   total<T: Area>(&[T])
                 |
         +-------+--------+
         v                v
   total::<Square>   total::<Circle>     direct calls, inlinable
                                         cost: code size, compile time
```

### 5.2 Dynamic dispatch

`dyn Area` erases the concrete type. A pointer to it is two words.

```text
 Box<dyn Area>
 +-----------+        +------------------+
 | data  ----+------> | Square { s: 2.0 }|
 | vtable ---+---+    +------------------+
 +-----------+   |    vtable for Square as Area
                 +--> +------------------+
                      | drop_in_place    |
                      | size, align      |
                      | area() --------> code
                      +------------------+
```

```rust
trait Area { fn area(&self) -> f64; }
struct Square(f64);
struct Circle(f64);
impl Area for Square { fn area(&self) -> f64 { self.0 * self.0 } }
impl Area for Circle { fn area(&self) -> f64 { 3.14 * self.0 * self.0 } }

fn total_static<T: Area>(xs: &[T]) -> f64 { xs.iter().map(|x| x.area()).sum() }
fn total_dyn(xs: &[Box<dyn Area>]) -> f64 { xs.iter().map(|x| x.area()).sum() }

fn main() {
    assert_eq!(total_static(&[Square(2.0), Square(1.0)]), 5.0);
    let mixed: Vec<Box<dyn Area>> = vec![Box::new(Square(2.0)), Box::new(Circle(1.0))];
    assert!(total_dyn(&mixed) > 7.0);
}
```

| Need | Use |
|---|---|
| speed, one type per use | generics |
| mixed types in one collection | `dyn Trait` |
| closed, known set of types | `enum` |
| hide a return type | `impl Trait` |

A trait can be used as `dyn` only if it is *dyn compatible*: broadly, its callable methods have no type parameters and do not return `Self` by value, and the trait does not require `Sized`.

### 5.3 Supertraits, blanket impls, default methods

```rust
use std::fmt::Display;

trait Named: Display {                        // supertrait
    fn shout(&self) -> String { self.to_string().to_uppercase() } // default
}
impl<T: Display> Named for T {}               // blanket impl

fn main() { assert_eq!("hi".shout(), "HI"); }
```

### 5.4 `Sized`

Type parameters are `Sized` by default. Write `T: ?Sized` to also accept `str`, `[u8]` and `dyn Trait` behind a pointer.

## 6. Associated types, GATs, higher-ranked bounds

**Generic parameter:** the caller may choose many. **Associated type:** the implementor fixes one.

```rust,ignore
trait From<T>  { fn from(t: T) -> Self; }          // many sources per type
trait Iterator { type Item;                        // one item type per iterator
                 fn next(&mut self) -> Option<Self::Item>; }
```

`Service<Request>` uses both: one service may handle several request types, and for each there is exactly one `Response`.

A **generic associated type** (GAT) lets the associated type take parameters, here a borrow of the iterator itself:

```rust
trait Lending {
    type Item<'a> where Self: 'a;
    fn next<'a>(&'a mut self) -> Option<Self::Item<'a>>;
}
struct Windows { data: Vec<i32>, pos: usize }
impl Lending for Windows {
    type Item<'a> = &'a mut [i32];
    fn next<'a>(&'a mut self) -> Option<Self::Item<'a>> {
        let p = self.pos;
        self.pos += 1;
        self.data.get_mut(p..p + 2)
    }
}
fn main() {
    let mut w = Windows { data: vec![1, 2, 3], pos: 0 };
    while let Some(s) = w.next() { s[1] += s[0]; }
    assert_eq!(w.data, [1, 3, 6]);
}
```

A **higher-ranked trait bound** says "for every lifetime":

```rust
fn apply<F>(f: F) -> usize where F: for<'a> Fn(&'a str) -> &'a str {
    let local = String::from("  hi ");   // the caller could not name this lifetime
    f(&local).len()
}
fn main() { assert_eq!(apply(str::trim), 2); }
```

## 7. Thread safety and `'static`

- `Send`: ownership may move to another thread.
- `Sync`: `&T` may be shared between threads (`T: Sync` exactly when `&T: Send`).
- `T: 'static`: `T` holds no borrows shorter than the program. An owned `String` qualifies. It does **not** mean the value lives forever.

The compiler derives `Send` and `Sync` from the fields.

| Type | Send | Sync | Why |
|---|---|---|---|
| `i32`, `String` | yes | yes | plain owned data |
| `Rc<T>` | no | no | non-atomic counter |
| `Cell<T>` (T: Send) | yes | no | unsynchronized mutation |
| `Arc<T>` (T: Send+Sync) | yes | yes | atomic counter |
| `Mutex<T>` (T: Send) | yes | yes | lock guards access |

```text
 Arc::clone copies a pointer, not the data

 thread A: a ---+
                +--> [ strong=2 | weak=1 | value ]
 thread B: b ---+           heap
```

```rust
use std::sync::{Arc, Mutex};
use std::thread;
fn main() {
    let n = Arc::new(Mutex::new(0));
    let hs: Vec<_> = (0..4).map(|_| {
        let n = Arc::clone(&n);
        thread::spawn(move || *n.lock().unwrap() += 1)   // needs Send + 'static
    }).collect();
    for h in hs { h.join().unwrap(); }
    assert_eq!(*n.lock().unwrap(), 4);
}
```

## 8. Closures

A closure is an anonymous struct holding its captures, plus a call method.

```text
 let k = 10; let f = move |x| x + k;

 struct __Closure { k: i32 }      f = [ k: 10 ]
```

| Trait | Call takes | Can be called |
|---|---|---|
| `FnOnce` | `self` | at least once |
| `FnMut` | `&mut self` | repeatedly, may mutate |
| `Fn` | `&self` | repeatedly, shared |

Every `Fn` is also `FnMut`, and every `FnMut` is `FnOnce`. **Design rule:** ask for the weakest ability you need, which accepts the most closures.

```rust
fn once<F: FnOnce() -> String>(f: F) -> String { f() }
fn twice<F: FnMut()>(mut f: F) { f(); f(); }
fn main() {
    let s = String::from("x");
    assert_eq!(once(move || s), "x");
    let mut c = 0;
    twice(|| c += 1);
    assert_eq!(c, 2);
}
```

## 9. Async internals

`async fn` returns a value implementing `Future`. Nothing runs until it is polled.

```rust,ignore
trait Future {
    type Output;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output>;
}
```

The compiler turns the body into a state machine:

```text
 async { let a = read().await; write(a).await; }

 [Start] --poll--> [AwaitRead] --ready--> [AwaitWrite] --ready--> [Done]
                    ^      |               ^      |
                    +------+               +------+
                    Pending                Pending
```

The executor and waker cooperate like this:

```text
 executor --poll--> future --registers waker--> I/O or timer
    ^                  |                            |
    |               Pending                     event occurs
    +-------- task re-queued <---- waker.wake() ----+
```

**Why `Pin`:** a suspended future may hold a reference into its own fields. Moving it would leave that reference dangling.

```text
 before move (0x100)        after a naive move (0x500)
 [buf | ref=0x100]          [buf | ref=0x100]  <- dangling
```

`Pin` promises the value will not move again. Types that do not care are `Unpin`.

A complete minimal executor:

```rust
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

struct Unpark(Thread);
impl Wake for Unpark { fn wake(self: Arc<Self>) { self.0.unpark(); } }

fn block_on<F: Future>(f: F) -> F::Output {
    let waker = Waker::from(Arc::new(Unpark(thread::current())));
    let mut cx = Context::from_waker(&waker);
    let mut f = Box::pin(f);
    loop {
        match f.as_mut().poll(&mut cx) {
            Poll::Ready(v) => return v,
            Poll::Pending => thread::park(),
        }
    }
}

struct YieldOnce(bool);
impl Future for YieldOnce {
    type Output = u8;
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<u8> {
        if self.0 { return Poll::Ready(7); }
        self.0 = true;
        cx.waker().wake_by_ref();
        Poll::Pending
    }
}

fn main() { assert_eq!(block_on(async { YieldOnce(false).await }), 7); }
```

**Cancellation:** dropping a future cancels it at its current await point. Keep state consistent at every `.await`.

## 10. Error design

| Situation | Choice |
|---|---|
| callers branch on the cause | an `enum` |
| callers only report it | `Box<dyn Error + Send + Sync>` |
| caller bug, broken invariant | `panic!` |
| expected absence | `Option` |

```rust
use std::{error::Error, fmt, num::ParseIntError};

#[derive(Debug)]
enum PortError { Parse(ParseIntError), Zero }

impl fmt::Display for PortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PortError::Parse(_) => f.write_str("port is not a number"),
            PortError::Zero => f.write_str("port is zero"),
        }
    }
}
impl Error for PortError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self { PortError::Parse(e) => Some(e), PortError::Zero => None }
    }
}
impl From<ParseIntError> for PortError {
    fn from(e: ParseIntError) -> Self { PortError::Parse(e) }
}
fn port(s: &str) -> Result<u16, PortError> {
    let p: u16 = s.parse()?;              // ? calls From
    if p == 0 { Err(PortError::Zero) } else { Ok(p) }
}
fn main() { assert!(port("80").is_ok()); assert!(port("0").is_err()); }
```

`E: Into<Box<dyn Error + Send + Sync>>` means "bring any error; I can box it".

## 11. Type-level design patterns

### 11.1 Newtype
Gives one representation distinct meanings: `struct UserId(u64); struct OrderId(u64);`

### 11.2 Typestate with `PhantomData`
Invalid call order does not compile.

```text
 Request<NoUrl> --url()--> Request<HasUrl> --send()--> response
```

```rust
use std::marker::PhantomData;
struct NoUrl; struct HasUrl;
struct Request<S> { url: String, _s: PhantomData<S> }
impl Request<NoUrl> {
    fn new() -> Self { Request { url: String::new(), _s: PhantomData } }
    fn url(self, u: &str) -> Request<HasUrl> { Request { url: u.into(), _s: PhantomData } }
}
impl Request<HasUrl> { fn send(self) -> String { format!("GET {}", self.url) } }
fn main() { assert_eq!(Request::new().url("/a").send(), "GET /a"); }
```

### 11.3 Builder
Use when there are many optional settings. Methods take `self` and return `Self`; a final `build()` validates.

### 11.4 Sealed trait
Users can call it but cannot implement it, so you can add methods later.

```rust,ignore
mod private { pub trait Sealed {} }
pub trait Protocol: private::Sealed { fn name(&self) -> &str; }
```

### 11.5 Extension trait
Adds methods to types you do not own: `trait StrExt { .. } impl StrExt for str { .. }`. `ServiceExt` in Tower works this way.

### 11.6 Type erasure
Turn an unnameable generic stack into one nameable type: `Box<dyn Trait>`. You pay an allocation and an indirect call.

### 11.7 RAII guard
Tie cleanup to `Drop`, as `MutexGuard` does.

## 12. Coherence, variance, API evolution

**Orphan rule (simplified):** to implement a trait for a type, your crate must own the trait or the type. This prevents two crates writing conflicting impls. Wrap in a newtype to get around it. Impls also may not overlap.

**Variance** says when one lifetime can stand in for another.

| Type | In `'a` | In `T` |
|---|---|---|
| `&'a T` | covariant | covariant |
| `&'a mut T` | covariant | invariant |
| `fn(T)` | n/a | contravariant |
| `Cell<T>` | n/a | invariant |

`&mut T` is invariant because otherwise you could write a short-lived reference into a slot that expects a long-lived one.

**Changes that usually break users:** adding a required trait method, tightening a bound, adding a variant to a public enum without `#[non_exhaustive]`, adding a public field to a struct users construct, losing `Send` on a returned type. Loosening a bound is usually safe.

## 13. Data structure and algorithm internals

Libraries choose structures from access patterns.

### 13.1 `Vec`: growable array
```text
 ptr --> [a][b][c][d][ ][ ][ ][ ]   len=4 cap=8
 push when full: allocate bigger block -> move elements -> free old
```
Index O(1). Push amortized O(1) thanks to geometric growth.

### 13.2 `VecDeque`: ring buffer
```text
 slots:  0   1   2   3   4   5   6   7
        [f] [g] [ ] [ ] [ ] [c] [d] [e]
                 ^           ^
               tail         head
 logical order: c d e f g
 physical index = (head + i) wrapped at cap
```
Push and pop at both ends are amortized O(1). Used for job and run queues.

### 13.3 `HashMap`: open addressing with control bytes (SwissTable design)
```text
 hash(key) --> high bits: 7-bit fingerprint h2
           --> low bits : starting position h1

 control: [EMPTY][h2=1a][DEL][h2=5c][EMPTY] ...
 slots:   [     ][k,v  ][   ][k,v  ][     ] ...

 lookup: compare a group of control bytes with h2 at once,
         check full keys only on matches, stop at an EMPTY
```
Average O(1). Needs `K: Eq + Hash`: the bounds come directly from the algorithm.

### 13.4 `BTreeMap`: wide, shallow tree
```text
                 [ 30 | 60 ]
               /      |      \
      [10|20]      [40|50]      [70|80|90]
```
O(log n), ordered iteration and ranges. Needs `K: Ord`.

### 13.5 `BinaryHeap`: tree stored in an array
```text
        9                index:  0  1  2  3  4
      /   \              value: [9][7][8][3][5]
     7     8             parent(i)=(i-1)/2
    / \                  children = 2i+1, 2i+2
   3   5
```
Push and pop O(log n). Suits timers and priorities.

### 13.6 Slab: stable integer keys
```text
 [0: task A] [1: free -> 3] [2: task C] [3: free -> end]
  free_head = 1
 insert: take free_head      remove: push slot onto free list
```
O(1). Async runtimes and servers use this idea to map tokens to tasks or connections.

```rust
enum Slot<T> { Free(Option<usize>), Used(T) }
struct Slab<T> { slots: Vec<Slot<T>>, free: Option<usize> }

impl<T> Slab<T> {
    fn new() -> Self { Slab { slots: Vec::new(), free: None } }
    fn insert(&mut self, v: T) -> usize {
        match self.free {
            Some(i) => {
                if let Slot::Free(next) = self.slots[i] { self.free = next; }
                self.slots[i] = Slot::Used(v);
                i
            }
            None => { self.slots.push(Slot::Used(v)); self.slots.len() - 1 }
        }
    }
    fn remove(&mut self, i: usize) -> Option<T> {
        if !matches!(self.slots.get(i), Some(Slot::Used(_))) { return None; }
        let old = std::mem::replace(&mut self.slots[i], Slot::Free(self.free));
        self.free = Some(i);
        match old { Slot::Used(v) => Some(v), Slot::Free(_) => None }
    }
}
fn main() {
    let mut s = Slab::new();
    let a = s.insert("a");
    s.insert("b");
    assert_eq!(s.remove(a), Some("a"));
    assert_eq!(s.insert("c"), a);
}
```
A real slab may add a generation number so an old key cannot reach a new occupant.

## 14. How the compiler checks your bounds

**Inference** collects equations between types and solves them by unification.

```text
 let mut v = Vec::new();    v : Vec<?T>
 v.push(1u8);               ?T = u8
```

**Trait solving** proves obligations recursively.

```text
 Prove:  Logging<Timeout<Hello>> : Service<String>
   needs Timeout<Hello> : Service<String>
      needs Hello : Service<String>      <- concrete impl, done
```

```text
 goal stack
 push goal -> find matching impl -> push its where-clauses -> repeat
 none matches  -> "trait bound not satisfied"
 never ends    -> "overflow evaluating the requirement"
```

This is why one missing bound deep in a stack produces a huge error at the outermost call.

## 15. Case study: a mini server framework

Requirements: users write handlers; features such as logging are reusable; many requests run concurrently; any error type is allowed.

Stages:

```text
 1. fn serve(h: Hello)                        one handler
 2. trait Service<Req>                        any handler
 3. trait Layer<S>                            reusable wrappers
 4. + Clone + Send + 'static                  one thread per request
 5. S::Error: Into<BoxError>                  any error
```

Architecture:

```text
 requests --> serve --clone--> thread --> Logging( Hello ) --> response
```

To stay with the standard library, this uses a thread per request and a synchronous `call`. Real Tower returns a `Future` and has `poll_ready` for backpressure; Tonic runs tasks on Tokio.

```rust
use std::error::Error;
use std::thread;

type BoxError = Box<dyn Error + Send + Sync>;

trait Service<Req> {
    type Response;
    type Error;
    fn call(&mut self, req: Req) -> Result<Self::Response, Self::Error>;
}

trait Layer<S> {
    type Service;
    fn layer(&self, inner: S) -> Self::Service;
}

#[derive(Clone)]
struct Hello;
impl Service<String> for Hello {
    type Response = String;
    type Error = std::convert::Infallible;
    fn call(&mut self, name: String) -> Result<String, Self::Error> {
        Ok(format!("hello {name}"))
    }
}

struct LogLayer;
#[derive(Clone)]
struct Logging<S> { inner: S }
impl<S> Layer<S> for LogLayer {
    type Service = Logging<S>;
    fn layer(&self, inner: S) -> Logging<S> { Logging { inner } }
}
impl<S, Req> Service<Req> for Logging<S>
where S: Service<Req>, Req: std::fmt::Debug {
    type Response = S::Response;
    type Error = S::Error;
    fn call(&mut self, req: Req) -> Result<S::Response, S::Error> {
        println!("request: {req:?}");
        self.inner.call(req)
    }
}

fn serve<L, S, Req>(layer: L, svc: S, reqs: Vec<Req>)
    -> Vec<Result<<L::Service as Service<Req>>::Response, BoxError>>
where
    L: Layer<S>,
    L::Service: Service<Req> + Clone + Send + 'static,
    <L::Service as Service<Req>>::Response: Send + 'static,
    <L::Service as Service<Req>>::Error: Into<BoxError>,
    Req: Send + 'static,
{
    let app = layer.layer(svc);
    let handles: Vec<_> = reqs.into_iter().map(|r| {
        let mut app = app.clone();
        thread::spawn(move || app.call(r).map_err(Into::into))
    }).collect();
    handles.into_iter()
        .map(|h| h.join().unwrap_or_else(|_| Err("handler panicked".into())))
        .collect()
}

fn main() {
    let out = serve(LogLayer, Hello, vec!["a".to_string(), "b".to_string()]);
    let ok: Vec<String> = out.into_iter().map(Result::unwrap).collect();
    assert_eq!(ok, ["hello a", "hello b"]);
}
```

| Bound | Line in the body that needs it |
|---|---|
| `L: Layer<S>` | `layer.layer(svc)` |
| `Clone` | `app.clone()` |
| `Send + 'static` | `thread::spawn` |
| `Into<BoxError>` | `map_err(Into::into)` |

## 16. Reading signatures and errors

1. Read the name, inputs and output first; skip the `where` clause.
2. Give long projections a nickname (`Wrapped = L::Service`).
3. Group bounds by parameter.
4. For each, ask which operation needs it.

For errors: read the **first** error, find "required by a bound in", then follow "required for ... to implement" down to the innermost type. To localize it, add an assertion:

```rust,ignore
fn assert_send<T: Send>(_: &T) {}
assert_send(&my_value);
```

`cargo expand` (a separate tool) shows macro output.

**Design smells:** many generic parameters users never vary; `'static` or `Clone` with no reason; lifetimes on long-lived structs; `dyn Any` where an enum would do.

## 17. Exercises with solutions

1. Why must `submit` in section 2 return `Err(job)` instead of `Err(())`?
2. Why is `Rc<i32>` rejected by `serve` as a response?
3. Write a layer that counts calls across clones. What field type do you need?
4. When would you replace `L::Service` with `Box<dyn ...>`?
5. Add a timeout requirement: where does it go?

**Answers**
1. The job was moved into the function; returning it lets the caller retry.
2. The response crosses threads and `Rc` is not `Send`.
3. `Arc<AtomicUsize>`, so clones share one counter.
4. When the stack's type must be stored or named, or differs at run time.
5. In a new layer. A synchronous call cannot be safely stopped from outside, which is one reason real designs return futures.

## Practice loop

Pick a small requirement. Write it concretely. Add one variation point. Let the compiler ask for bounds, and write beside each bound the line that needs it. Then read the same idea in a real library's source.

Further reading: *The Rust Programming Language*, the *Rust Reference*, the *Rustonomicon* (variance, unsafe), the *Async Book*, and the *Rust API Guidelines*.

**Not covered in depth:** `unsafe` and FFI, macros, const generics, atomics and memory ordering. Each deserves its own study.

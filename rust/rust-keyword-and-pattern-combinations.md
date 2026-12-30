# Combining Keywords and Syntax in Rust

A guide to `if let` and the wider family of pattern-matching and keyword combinations.

**Assumed toolchain:** a current stable compiler with the **2024 edition** (`edition = "2024"` in `Cargo.toml`). Code blocks are complete programs unless marked otherwise. Blocks tagged `compile_fail` are intentionally wrong.

## Contents

1. [The idea behind the combinations](#1-the-idea-behind-the-combinations)
2. [Patterns: the foundation](#2-patterns-the-foundation)
3. [`match`](#3-match)
4. [`if let`](#4-if-let)
5. [`else`, `else if`, `else if let`](#5-else-else-if-else-if-let)
6. [Let chains](#6-let-chains)
7. [`while let`](#7-while-let)
8. [`let ... else`](#8-let--else)
9. [Match guards and `if let` guards](#9-match-guards-and-if-let-guards)
10. [`matches!`](#10-matches)
11. [Patterns in `let`, `for`, and parameters](#11-patterns-in-let-for-and-parameters)
12. [Pattern syntax in depth](#12-pattern-syntax-in-depth)
13. [Ownership and binding modes](#13-ownership-and-binding-modes)
14. [Temporaries, drop order, and the 2024 edition](#14-temporaries-drop-order-and-the-2024-edition)
15. [Loops, labels, and `break` with values](#15-loops-labels-and-break-with-values)
16. [`?` compared with the `let` forms](#16--compared-with-the-let-forms)
17. [Other keyword combinations](#17-other-keyword-combinations)
18. [Choosing a construct](#18-choosing-a-construct)
19. [Common mistakes](#19-common-mistakes)
20. [Exercises](#20-exercises)
21. [Cheat sheet](#21-cheat-sheet)

---

## 1. The idea behind the combinations

`if let` is best understood as a piece of syntax in its own right, not as `if` followed by an ordinary `let` statement.

- An ordinary `let` statement *must* succeed. It cannot be used as a condition and has no boolean value.
- `if let PATTERN = EXPRESSION` *tries* to match. If the pattern fits, its variables are bound and the block runs. If not, the block is skipped.

So you cannot combine Rust keywords freely. Each valid combination is a specific form defined by the language grammar. What ties most of them together is one concept: **the pattern**.

```rust
fn main() {
    let config_max: Option<u8> = Some(3);

    // The verbose form
    match config_max {
        Some(max) => println!("max is {max}"),
        _ => (),
    }

    // The concise form
    if let Some(max) = config_max {
        println!("max is {max}");
    }
}
```

**The trade-off:** `match` forces you to handle every case. `if let` gives up that check in exchange for brevity. If someone later adds an enum variant, `match` without `_` stops compiling and tells you where to look. `if let` stays silent.

---

## 2. Patterns: the foundation

A pattern describes the shape of a value. It can test the value, pull it apart, and name the pieces.

### Refutable and irrefutable patterns

| Kind | Meaning | Examples | Where it is used |
|---|---|---|---|
| Irrefutable | Always matches | `x`, `(a, b)`, `Point { x, y }`, `_` | `let`, `for`, function and closure parameters |
| Refutable | May fail to match | `Some(x)`, `Ok(v)`, `5`, `[first, ..]` | `if let`, `while let`, `let else`, `match` arms |

A plain `let` rejects a refutable pattern, because there would be nothing to do on failure:

```rust,compile_fail
fn main() {
    let value: Option<i32> = None;
    let Some(x) = value; // error[E0005]: refutable pattern
    println!("{x}");
}
```

The reverse case, `if let x = 5`, compiles but triggers a warning, since the condition can never fail.

### Reading direction

In every `let` form, the **pattern is on the left** and the **value is on the right**:

```text
if let   Some(n)   =   "42".parse::<i32>().ok()
         pattern       expression (the "scrutinee")
```

A single `=` is correct here. It means "match against", not "compare for equality".

---

## 3. `match`

`match` is the general construct the shorter forms are derived from.

```rust
enum Message {
    Quit,
    Move { x: i32, y: i32 },
    Write(String),
    ChangeColor(u8, u8, u8),
}

fn describe(msg: &Message) -> String {
    match msg {
        Message::Quit => String::from("quit"),
        Message::Move { x, y } => format!("move to ({x}, {y})"),
        Message::Write(text) => format!("write {text:?}"),
        Message::ChangeColor(r, g, b) => format!("color #{r:02x}{g:02x}{b:02x}"),
    }
}

fn main() {
    let all = [
        Message::Quit,
        Message::Move { x: 1, y: 2 },
        Message::Write("hi".into()),
        Message::ChangeColor(255, 128, 0),
    ];
    for m in &all {
        println!("{}", describe(m));
    }
}
```

Key rules:

- **Exhaustive:** every possible value must be covered.
- **Ordered:** arms are tried top to bottom, and the first fit wins.
- **An expression:** it produces a value, so all arms must have compatible types. Arms that `return`, `break`, `continue`, or `panic!` fit any type, because their type is `!` (never).

---

## 4. `if let`

```text
if let PATTERN = EXPRESSION {
    // bindings from PATTERN are visible here
}
```

### With `else`

`else` plays the role of the `_` arm. Because `if let` is an expression, both branches can produce a value.

```rust
fn main() {
    let port: Option<u16> = None;

    let chosen = if let Some(p) = port { p } else { 8080 };

    println!("{chosen}");
}
```

For a case this simple, `port.unwrap_or(8080)` is clearer still. Prefer `Option` and `Result` methods when one says exactly what you mean.

### Bindings are scoped to the block

```rust,compile_fail
fn main() {
    let v = Some(1);
    if let Some(n) = v {
        println!("{n}");
    }
    println!("{n}"); // error: `n` does not exist here
}
```

### Shadowing

Reusing the name is idiomatic. Inside the block, `name` is the unwrapped value.

```rust
fn main() {
    let name: Option<&str> = Some("Asha");

    if let Some(name) = name {
        println!("{}", name.len());
    }
}
```

---

## 5. `else`, `else if`, `else if let`

These can be mixed in one ladder. Unlike `match`, the conditions do not need to involve the same value.

```rust
fn main() {
    let favorite: Option<&str> = None;
    let is_tuesday = false;
    let age: Result<u8, _> = "34".parse::<u8>();

    if let Some(color) = favorite {
        println!("Using {color}");
    } else if is_tuesday {
        println!("Tuesday is green");
    } else if let Ok(age) = age {
        if age > 30 {
            println!("Purple");
        } else {
            println!("Orange");
        }
    } else {
        println!("Blue");
    }
}
```

The compiler does **not** check that such a ladder covers all cases. If you are testing one value against several patterns, use `match`.

---

## 6. Let chains

*Stable since Rust 1.88, in the 2024 edition only.*

A let chain joins `let` matches and boolean tests with `&&` inside `if` or `while`.

### Before

```rust
fn main() {
    let input: Option<&str> = Some("42");

    if let Some(text) = input {
        if let Ok(number) = text.parse::<i32>() {
            if number > 10 {
                println!("big number: {number}");
            }
        }
    }
}
```

### After

```rust
fn main() {
    let input: Option<&str> = Some("42");

    if let Some(text) = input
        && let Ok(number) = text.parse::<i32>()
        && number > 10
    {
        println!("big number: {number}");
    } else {
        println!("no match");
    }
}
```

### Rules

1. Conditions are evaluated **left to right** and stop at the first failure.
2. Each binding is visible to **later conditions** and to the body, but not to `else`.
3. Only `&&` is allowed. `||` cannot join `let` conditions, because a binding might then not exist.
4. A `let` cannot be wrapped in parentheses, negated with `!`, or stored in a variable.

For "either of these shapes", use an or-pattern inside one `let`:

```rust
enum Event { Click(u32), Tap(u32), Idle }

fn main() {
    for e in [Event::Click(1), Event::Tap(2), Event::Idle] {
        if let Event::Click(id) | Event::Tap(id) = e
            && id > 0
        {
            println!("pointer {id}");
        }
    }
}
```

---

## 7. `while let`

`while let` repeats **as long as the pattern keeps matching**. The expression is evaluated again on every iteration.

```rust
fn main() {
    let mut stack = vec![1, 2, 3];

    while let Some(top) = stack.pop() {
        println!("{top}"); // 3, 2, 1
    }
}
```

### Queues and graph traversal

The body may add more work, which makes this a standard shape for search algorithms.

```rust
use std::collections::VecDeque;

fn main() {
    let tree = [vec![1, 2], vec![3], vec![], vec![]];
    let mut queue = VecDeque::from([0]);

    while let Some(node) = queue.pop_front() {
        println!("visit {node}");
        queue.extend(&tree[node]);
    }
}
```

### Channels

```rust
use std::sync::mpsc;
use std::thread;

fn main() {
    let (tx, rx) = mpsc::channel();

    thread::spawn(move || {
        for n in 1..=3 {
            tx.send(n).unwrap();
        }
    }); // tx is dropped here, which ends the loop below

    while let Ok(n) = rx.recv() {
        println!("got {n}");
    }
}
```

### With a chain

```rust
fn main() {
    let mut items = vec![50, 3, 8, 9];

    while let Some(&last) = items.last()
        && last < 10
    {
        items.pop();
    }

    println!("{items:?}"); // [50]
}
```

`while let` has no `else`. To iterate over an iterator you do not otherwise touch, `for` is preferred.

---

## 8. `let ... else`

*Stable since Rust 1.65.*

`let else` is for the opposite situation from `if let`: you want the bindings to stay available **afterwards**, and failure should leave early.

```text
let PATTERN = EXPRESSION else {
    // must diverge: return, break, continue, panic!, etc.
};
// bindings from PATTERN are visible from here on
```

```rust
fn parse_pair(line: &str) -> Option<(&str, u32)> {
    let Some((key, raw)) = line.split_once('=') else {
        return None;
    };
    let Ok(value) = raw.trim().parse::<u32>() else {
        return None;
    };
    Some((key.trim(), value))
}

fn main() {
    println!("{:?}", parse_pair("width = 80"));
    println!("{:?}", parse_pair("nonsense"));
}
```

This keeps the successful path flat instead of nesting it one level deeper per check.

### Inside loops

```rust
fn main() {
    let mut total = 0;
    for word in "10 x 20 y".split_whitespace() {
        let Ok(n) = word.parse::<i32>() else {
            continue;
        };
        total += n;
    }
    println!("{total}"); // 30
}
```

### Limitations

- The `else` block cannot fall through.
- The `else` block cannot see what failed to match. If you need the error value, use `match`.
- `let else` does not support `&&` chains.

```rust,compile_fail
fn main() {
    let v: Option<i32> = None;
    let Some(x) = v else {
        println!("nothing"); // error: this block must diverge
    };
    println!("{x}");
}
```

---

## 9. Match guards and `if let` guards

### Boolean guards

A guard adds a condition to an arm. If it is false, matching continues with the next arm.

```rust
fn main() {
    let pair = (4, -4);

    let label = match pair {
        (x, y) if x == y => "equal",
        (x, y) if x + y == 0 => "opposites",
        (x, _) if x % 2 == 0 => "first is even",
        _ => "other",
    };

    println!("{label}");
}
```

A guard applies to the **whole** or-pattern: `4 | 5 | 6 if flag` means `(4 | 5 | 6) if flag`.

### `if let` guards

*Stable since Rust 1.95.* A guard can now match a pattern too, and can chain with `&&`.

```rust
enum Command<'a> {
    Set(&'a str),
    Reset,
}

fn run(cmd: Command) -> String {
    match cmd {
        Command::Set(raw) if let Ok(n) = raw.parse::<u32>() && n <= 100 => {
            format!("level {n}")
        }
        Command::Set(raw) => format!("rejected {raw:?}"),
        Command::Reset => "reset".to_string(),
    }
}

fn main() {
    println!("{}", run(Command::Set("40")));
    println!("{}", run(Command::Set("loud")));
    println!("{}", run(Command::Reset));
}
```

**Exhaustiveness:** the compiler does not count guarded arms towards coverage, whether the guard is boolean or `if let`. You still need an unguarded arm for those values.

---

## 10. `matches!`

When you only need a `true` or `false` answer, use the `matches!` macro.

```rust
fn main() {
    let c = 'f';
    let is_hex_letter = matches!(c, 'a'..='f' | 'A'..='F');

    let score: Option<u32> = Some(91);
    let is_top = matches!(score, Some(n) if n >= 90);

    println!("{is_hex_letter} {is_top}");
}
```

It reads well inside iterator adapters: `items.iter().filter(|x| matches!(x, Some(_)))`.

---

## 11. Patterns in `let`, `for`, and parameters

These positions require irrefutable patterns.

```rust
struct Point { x: i32, y: i32 }

fn length_squared(&(x, y): &(i32, i32)) -> i32 {
    x * x + y * y
}

fn main() {
    // let
    let (a, b) = (1, 2);
    let Point { x, y: height } = Point { x: 3, y: 4 };
    let [first, .., last] = [10, 20, 30, 40];

    // for
    for (index, ch) in "ab".chars().enumerate() {
        println!("{index}: {ch}");
    }

    // closure parameters
    let sums: Vec<i32> = [(1, 2), (3, 4)].iter().map(|&(p, q)| p + q).collect();

    println!("{a} {b} {x} {height} {first} {last}");
    println!("{sums:?} {}", length_squared(&(3, 4)));
}
```

### Destructuring assignment

You can also destructure into variables that already exist:

```rust
fn main() {
    let (mut a, mut b) = (1, 2);
    (a, b) = (b, a + b);
    println!("{a} {b}"); // 2 3
}
```

---

## 12. Pattern syntax in depth

| Syntax | Meaning |
|---|---|
| `42`, `'a'`, `"hi"`, `true` | Literal |
| `name` | Bind the value to `name` |
| `_` | Match anything, bind nothing |
| `_name` | Bind, but silence the unused warning |
| `..` | Ignore the remaining fields or elements |
| `a \| b` | Either pattern |
| `1..=9`, `10..`, `..0` | Ranges (numbers and `char`) |
| `(a, b)` | Tuple |
| `Point { x, .. }` | Struct |
| `Some(x)` | Tuple-like variant |
| `[a, b]`, `[head, tail @ ..]` | Array or slice |
| `&p` | Match through a reference |
| `n @ pattern` | Bind `n` while also testing `pattern` |
| `CONSTANT` | Compare with a named constant |

### `@` bindings

```rust
struct User { age: u8 }

fn main() {
    let user = User { age: 15 };

    if let User { age: n @ 13..=19 } = user {
        println!("teenager of {n}");
    }
}
```

### Slice patterns

```rust
fn describe(v: &[i32]) -> String {
    match v {
        [] => "empty".into(),
        [one] => format!("one: {one}"),
        [first, rest @ ..] if rest.contains(first) => format!("{first} repeats"),
        [first, .., last] => format!("{first} to {last}"),
    }
}

fn main() {
    for v in [&[][..], &[1], &[2, 3, 2], &[4, 5, 6]] {
        println!("{}", describe(v));
    }
}
```

### Nested patterns

```rust
enum Color { Rgb(u8, u8, u8), Named(&'static str) }
enum Shape { Dot { color: Option<Color> } }

fn main() {
    let s = Shape::Dot { color: Some(Color::Rgb(200, 0, 0)) };

    if let Shape::Dot { color: Some(Color::Rgb(r @ 128.., _, _)) } = s {
        println!("strong red: {r}");
    }

    let other = Color::Named("teal");
    if let Color::Named(n) = other {
        println!("{n}");
    }
}
```

### A classic trap: names versus constants

A lowercase name in a pattern creates a **new binding**. It does not compare with an existing variable.

```rust
const LIMIT: i32 = 10;

fn main() {
    let expected = 5;
    let actual = 7;

    match actual {
        LIMIT => println!("at the limit"),       // compares with 10
        n if n == expected => println!("as expected"), // compares with 5
        other => println!("got {other}"),        // binds anything
    }
}
```

---

## 13. Ownership and binding modes

Matching a value by value can **move** data out of it.

```rust,compile_fail
fn main() {
    let name = Some(String::from("Ravi"));

    if let Some(s) = name {
        println!("{s}");
    } // the String was moved into `s` and dropped here

    println!("{name:?}"); // error[E0382]: borrow of partially moved value
}
```

Three fixes:

```rust
fn main() {
    let mut name = Some(String::from("Ravi"));

    // 1. Match on a shared reference: s is &String
    if let Some(s) = &name {
        println!("{s}");
    }

    // 2. Match on a mutable reference: s is &mut String
    if let Some(s) = &mut name {
        s.push('!');
    }

    // 3. Borrow inside the pattern: s is &String
    if let Some(ref s) = name {
        println!("{s}");
    }

    println!("{name:?}");
}
```

The first two rely on **default binding modes** (often called match ergonomics): matching a non-reference pattern against a reference makes the bindings references. `ref` and `ref mut` are the explicit, older way.

### `mut` in patterns

`mut` makes the new variable changeable. It does not change the original.

```rust
fn main() {
    let count = Some(1);

    if let Some(mut n) = count {
        n += 1;
        println!("{n}"); // 2
    }

    println!("{count:?}"); // Some(1), because i32 was copied
}
```

### `_` does not move, `_x` does

```rust
fn main() {
    let name = Some(String::from("Ravi"));

    if let Some(_) = name {} // nothing is bound or moved

    println!("{name:?}");
}
```

Writing `Some(_s)` instead would move the `String`.

---

## 14. Temporaries, drop order, and the 2024 edition

The expression after `=` can create temporary values, such as a lock guard. Where they are dropped matters.

- In `match`, temporaries in the scrutinee live until the **end of the whole `match`**.
- In `if let` (2024 edition), they are dropped **before the `else` block** runs.
- In earlier editions, `if let` kept them alive through `else`, which could cause deadlocks.

```rust
use std::sync::Mutex;

fn main() {
    let cache: Mutex<Option<u32>> = Mutex::new(None);

    if let Some(v) = *cache.lock().unwrap() {
        println!("cached {v}");
    } else {
        // Safe in edition 2024: the first guard has been released.
        *cache.lock().unwrap() = Some(1);
    }

    println!("{:?}", cache.lock().unwrap());
}
```

Writing the same logic with `match` would try to lock twice while the first guard is still held. To release early in any construct, copy the value out first:

```rust
use std::sync::Mutex;

fn main() {
    let data = Mutex::new(vec![1, 2]);
    let len = data.lock().unwrap().len(); // guard dropped at the semicolon

    match len {
        0 => println!("empty"),
        _ => data.lock().unwrap().push(3),
    }
}
```

---

## 15. Loops, labels, and `break` with values

`loop` is an expression, and `break` can hand back a value. Labels let `break` and `continue` target an outer loop.

```rust
fn main() {
    let grid = [[1, 2], [3, 4]];

    let found = 'search: {
        for (r, row) in grid.iter().enumerate() {
            for (c, &v) in row.iter().enumerate() {
                if v == 3 {
                    break 'search Some((r, c));
                }
            }
        }
        None
    };

    let mut n = 1;
    let power = loop {
        if n > 100 {
            break n;
        }
        n *= 2;
    };

    println!("{found:?} {power}");
}
```

`'search: { ... }` is a **labeled block**: you can leave it early without writing a function.

---

## 16. `?` compared with the `let` forms

`?` unwraps success or returns the failure from the enclosing function (converting the error with `From`).

```rust
use std::num::ParseIntError;

fn add(a: &str, b: &str) -> Result<i32, ParseIntError> {
    Ok(a.parse::<i32>()? + b.parse::<i32>()?)
}

fn main() {
    println!("{:?}", add("1", "2"));
    println!("{:?}", add("1", "z"));
}
```

| You want to... | Use |
|---|---|
| Pass the failure to the caller | `?` |
| Leave early with custom logic (`continue`, a different return) | `let else` |
| Do something only on success | `if let` |
| Use the error value itself | `match` |

---

## 17. Other keyword combinations

These are not pattern matching, but they are the other places where Rust keywords appear together.

### Visibility

| Form | Visible to |
|---|---|
| `pub` | Anyone who can reach the parent |
| `pub(crate)` | The current crate |
| `pub(super)` | The parent module |
| `pub(in crate::a)` | The named ancestor module |

```rust
mod shop {
    pub mod till {
        pub(crate) fn open() -> &'static str { super::secret() }
        pub(super) const FLOAT: u32 = 100;
    }
    fn secret() -> &'static str { "open" }
    pub fn float() -> u32 { till::FLOAT }
}

use crate::shop::till as register;

fn main() {
    println!("{} {}", register::open(), shop::float());
}
```

### `impl`, `dyn`, `for`, and `where`

```rust
use std::fmt::Display;

struct Meters(f64);

// impl Trait for Type
impl Display for Meters {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} m", self.0)
    }
}

// impl Trait in argument position: a generic type
fn show(item: impl Display) {
    println!("{item}");
}

// impl Trait in return position: one hidden concrete type
fn evens() -> impl Iterator<Item = u32> {
    (0..).step_by(2)
}

// &dyn Trait and Box<dyn Trait>: chosen at run time
fn show_all(items: &[Box<dyn Display>]) {
    for item in items {
        println!("{item}");
    }
}

// where clause with a higher-ranked bound, for<'a>
fn apply<F>(f: F) -> usize
where
    F: for<'a> Fn(&'a str) -> &'a str,
{
    f("  hi  ").len()
}

fn main() {
    show(Meters(3.0));
    println!("{:?}", evens().take(3).collect::<Vec<_>>());
    show_all(&[Box::new(1), Box::new("two")]);
    println!("{}", apply(|s| s.trim()));
}
```

Note that `for` has three unrelated jobs: loops, `impl ... for`, and `for<'a>`.

### `const` and `static`

```rust
const fn square(n: usize) -> usize { n * n }

static GREETING: &str = "hello";

fn main() {
    const AREA: usize = square(12);          // computed at compile time
    let table = [0u8; const { square(2) }]; // inline const block
    println!("{GREETING} {AREA} {}", table.len());
}
```

### `move` closures

`move` makes a closure take ownership of what it captures, which threads usually require.

```rust
use std::thread;

fn main() {
    let data = vec![1, 2, 3];
    let handle = thread::spawn(move || data.iter().sum::<i32>());
    println!("{}", handle.join().unwrap());
}
```

### `async` and `.await`

The forms are `async fn`, `async { }`, `async move { }`, and async closures `async || { }` (Rust 1.85). Futures do nothing until polled. Real programs use a runtime such as Tokio. This example polls by hand only to stay dependency-free, and works because these futures never wait.

```rust
use std::future::Future;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

async fn double(n: u32) -> u32 { n * 2 }

fn main() {
    let base = 5;
    let add = async move |n| double(n).await + base;

    let future = pin!(async move {
        if let n @ 1.. = add(1).await {
            println!("{n}");
        }
    });

    let mut cx = Context::from_waker(Waker::noop());
    assert!(matches!(future.poll(&mut cx), Poll::Ready(())));
}
```

### `unsafe` and `extern`

`unsafe` marks code whose safety the compiler cannot verify. In the 2024 edition, `extern` blocks must be written `unsafe extern`, and unsafe operations inside an `unsafe fn` should still sit in an `unsafe { }` block.

```rust
unsafe extern "C" {
    safe fn abs(x: i32) -> i32;
}

/// # Safety
/// `p` must be valid for reads.
unsafe fn read(p: *const i32) -> i32 {
    unsafe { *p }
}

fn main() {
    let x = -7;
    let y = unsafe { read(&x) };
    println!("{}", abs(y));
}
```

### `as` and `use`

`as` converts primitive types (`300i32 as u8` gives `44`, silently truncating), renames imports (`use std::fmt::Result as FmtResult;`), and imports a trait anonymously (`use std::io::Write as _;`). Prefer `u8::try_from(x)` when truncation would be a bug.

---

## 18. Choosing a construct

| Situation | Best choice |
|---|---|
| Several cases, all must be handled | `match` |
| One case matters, ignore the rest | `if let` |
| One case versus everything else | `if let ... else` |
| Several dependent conditions | let chain |
| Repeat while a value keeps matching | `while let` |
| Unwrap or leave early | `let else` |
| Propagate an error | `?` |
| Just need a boolean | `matches!` |
| Extra condition on one arm | match guard |
| Shape that cannot fail | plain `let` or `for` |

---

## 19. Common mistakes

1. **Writing `==` instead of `=`.** `if let Some(x) == v` is a syntax error.
2. **Swapping the sides.** The pattern goes on the left.
3. **Expecting comparison from a name.** `Some(expected)` binds a new variable. Use a guard.
4. **Accidentally moving a value.** Match on `&value` if you need it afterwards.
5. **Using `||` between `let` conditions.** Use an or-pattern.
6. **Using let chains on an old edition.** Set `edition = "2024"`.
7. **Hiding new variants.** A `_` arm or `if let` will not warn you when an enum grows.
8. **Holding a lock across a `match`.** Copy the needed value out first.

---

## 20. Exercises

Try each before reading the solution.

1. Given `Option<&str>`, print the length only if present and longer than 3.
2. Sum numbers from the end of a `Vec<i32>` until you meet a negative one.
3. Write `initials(full: &str) -> Option<(char, char)>` using `let else`.

```rust
fn exercise1(v: Option<&str>) {
    if let Some(s) = v
        && s.len() > 3
    {
        println!("{}", s.len());
    }
}

fn exercise2(mut v: Vec<i32>) -> i32 {
    let mut sum = 0;
    while let Some(n) = v.pop()
        && n >= 0
    {
        sum += n;
    }
    sum
}

fn initials(full: &str) -> Option<(char, char)> {
    let Some((first, last)) = full.split_once(' ') else {
        return None;
    };
    let (Some(a), Some(b)) = (first.chars().next(), last.chars().next()) else {
        return None;
    };
    Some((a, b))
}

fn main() {
    exercise1(Some("rusty"));
    println!("{}", exercise2(vec![9, -1, 2, 3])); // 5
    println!("{:?}", initials("Grace Hopper"));
}
```

---

## 21. Cheat sheet

Fragments for reference, not a runnable program:

```text
match v { P1 => a, P2 if cond => b, _ => c }
match v { P if let Q = f() && cond => a, _ => b }

if let P = v { }
if let P = v { } else { }
if a { } else if let P = v { } else { }
if let P = v && let Q = w && cond { }        // edition 2024

while let P = next() { }
while let P = next() && cond { }             // edition 2024

let P = v else { return; };
matches!(v, P if cond)

for (a, b) in iter { }
'label: loop { break 'label value; }
```

### When each feature arrived

| Feature | Stable since |
|---|---|
| `let else` | 1.65 |
| Async closures | 1.85 |
| 2024 edition | 1.85 |
| Let chains (2024 edition) | 1.88 |
| `if let` guards | 1.95 |

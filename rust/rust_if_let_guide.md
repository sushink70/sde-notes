# A Complete Guide to `if let` and Pattern Matching in Rust

## Contents

1. Variables, values and enums
2. `Option<T>`
3. `match`
4. `if let`
5. `else`, `else if`, `else if let`
6. Pattern syntax
7. Ownership and borrowing
8. `let ... else`
9. `while let`
10. `Result<T, E>` and `?`
11. `matches!` and `Option` methods
12. Let chains and `if let` guards
13. Temporaries and locks
14. Choosing the right tool
15. Common mistakes
16. Exercises

---

## 1. Variables, values and enums

`let` creates a variable:

```rust
let max = 3u8; // an 8-bit unsigned integer, 0 to 255
```

An **enum** is a type whose value is exactly one of several **variants**. A variant may carry data.

```rust
enum Message {
    Quit,                      // no data
    Write(String),             // one unnamed field
    Move { x: i32, y: i32 },   // named fields
}
```

To get at the data, you must first check which variant you have. **Pattern matching** does both in one step.

## 2. `Option<T>`

Rust has no `null`. A value that may be missing has the type `Option<T>`:

```rust
enum Option<T> {
    None,
    Some(T),
}
```

`T` stands for any type.

```rust
let a: Option<u8> = Some(3);
let b: Option<u8> = None;
```

`Some(3)` is not the same type as `3`. This will not compile:

```rust,compile_fail
let total = Some(3u8) + 1; // error: cannot add an integer to an Option
```

This forces you to handle the missing case before using the value.

## 3. `match`

`match` compares a value with patterns from top to bottom and runs the first one that fits.

```rust
let config_max = Some(3u8);

match config_max {
    Some(max) => println!("Maximum is {max}"),
    None => println!("No maximum set"),
}
```

`match` is **exhaustive**: every possible value must be covered, or the compiler rejects the code. `_` means "anything else".

```rust
match config_max {
    Some(max) => println!("Maximum is {max}"),
    _ => (), // () means "do nothing"
}
```

`match` is also an expression, so it can produce a value:

```rust
let limit = match config_max {
    Some(max) => max,
    None => 10,
};
```

## 4. `if let`

When you care about only one pattern, `if let` is shorter:

```rust
let config_max = Some(3u8);

if let Some(max) = config_max {
    println!("The maximum is configured to be {max}");
}
```

The general form is:

```text
if let PATTERN = VALUE {
    // runs only if VALUE fits PATTERN
}
```

Step by step:

1. Rust looks at `config_max`.
2. It tests it against `Some(max)`.
3. On a fit, the inner value is bound to `max`.
4. `max` exists only inside the braces.

The trade-off: you write less, but the compiler no longer checks that you handled every case.

## 5. `else`, `else if`, `else if let`

```rust
let color: Option<&str> = None;
let is_tuesday = false;
let age: Result<u8, std::num::ParseIntError> = "34".parse();

if let Some(c) = color {
    println!("Using your color, {c}");
} else if is_tuesday {
    println!("Tuesday is green");
} else if let Ok(a) = age {
    println!("Age is {a}");
} else {
    println!("Using blue");
}
// prints: Age is 34
```

Each condition can test something unrelated. `if let ... else` can also produce a value, as long as both branches have the same type:

```rust
let limit = if let Some(max) = config_max { max } else { 10 };
```

## 6. Pattern syntax

These patterns work in `match`, `if let`, `while let` and `let ... else`.

**Literals, alternatives and ranges**

```rust
let n = 7;

if let 7 = n { println!("seven"); }
if let 1 | 3 | 5 | 7 | 9 = n { println!("small odd number"); }
if let 1..=10 = n { println!("between 1 and 10"); }
```

**Tuples**

```rust
let point = (0, 5);

if let (0, y) = point {
    println!("On the y-axis at {y}");
}
```

**Structs.** `..` ignores the remaining fields.

```rust
struct User { name: String, age: u8, active: bool }

let user = User { name: String::from("Asha"), age: 30, active: true };

if let User { active: true, ref name, .. } = user {
    println!("{name} is active");
}
```

**Enums**

```rust
let msg = Message::Move { x: 3, y: 4 };

if let Message::Move { x, y } = msg {
    println!("Move to {x}, {y}");
}
```

**Nested patterns**

```rust
let reading: Option<Result<i32, String>> = Some(Ok(42));

if let Some(Ok(value)) = reading {
    println!("Got {value}");
}
```

**Slices and arrays**

```rust
let nums = [1, 2, 3, 4];

if let [first, .., last] = nums {
    println!("{first} to {last}"); // 1 to 4
}

if let [head, rest @ ..] = &nums[..] {
    println!("{head}, then {rest:?}"); // 1, then [2, 3, 4]
}
```

**Bindings with `@`** test a value and keep it:

```rust
if let Some(age @ 13..=19) = Some(15) {
    println!("Teenager aged {age}");
}
```

**Ignoring values:** `_` binds nothing, while `_name` binds but silences the unused warning.

**Refutable and irrefutable patterns.** A *refutable* pattern can fail, such as `Some(x)`. An *irrefutable* one always fits, such as `x` or `(a, b)`. Plain `let` needs an irrefutable pattern. `if let` is meant for refutable ones, and warns otherwise.

**Shadowing trap.** A name in a pattern creates a *new* variable. It does not compare with an existing one.

```rust
let expected = 5;
let actual = Some(10);

if let Some(expected) = actual {
    println!("{expected}"); // prints 10
}

if actual == Some(expected) {
    println!("equal"); // this is how to compare
}
```

## 7. Ownership and borrowing

Binding a non-`Copy` value such as a `String` **moves** it:

```rust,compile_fail
let name = Some(String::from("Asha"));

if let Some(n) = name {
    println!("{n}");
}
println!("{name:?}"); // error: name was partially moved
```

Match on a reference to borrow instead:

```rust
let name = Some(String::from("Asha"));

if let Some(n) = &name {
    println!("{n}"); // n is &String
}
println!("{name:?}"); // still usable
```

Use `&mut` to change the value in place:

```rust
let mut count = Some(1);

if let Some(c) = &mut count {
    *c += 1;
}
println!("{count:?}"); // Some(2)
```

The `ref` and `ref mut` keywords borrow a single binding inside a pattern. Simple values like `u8` are `Copy`, so they are copied and the original stays usable.

## 8. `let ... else`

Available since Rust 1.65. Use it to **exit early** when a pattern fails.

```rust
fn show(config_max: Option<u8>) {
    let Some(max) = config_max else {
        println!("No maximum");
        return;
    };

    println!("Maximum is {max}"); // max is usable from here on
}
```

The `else` block must leave the current flow, using `return`, `break`, `continue` or `panic!`. It keeps the main logic from drifting rightwards into nested blocks.

## 9. `while let`

Repeats for as long as the pattern fits:

```rust
let mut stack = vec![1, 2, 3];

while let Some(top) = stack.pop() {
    println!("{top}"); // 3, 2, 1
}
```

`pop` returns `None` when the vector is empty, which ends the loop. For simply visiting each item of a collection, prefer `for`.

## 10. `Result<T, E>` and `?`

`Result` represents success or failure:

```rust
enum Result<T, E> {
    Ok(T),
    Err(E),
}
```

```rust
if let Err(e) = std::fs::remove_file("temp.txt") {
    eprintln!("Could not delete: {e}");
}
```

`if let Ok(x)` throws the error away. Use `match` when you need both sides. To pass an error to the caller, use `?`:

```rust
fn read_number(text: &str) -> Result<u8, std::num::ParseIntError> {
    let n = text.trim().parse::<u8>()?;
    Ok(n)
}
```

## 11. `matches!` and `Option` methods

`matches!` returns `true` or `false`:

```rust
let c = 'f';
let is_letter = matches!(c, 'a'..='z' | 'A'..='Z');
```

Methods often replace a whole `if let`:

```rust
let max: Option<u8> = Some(3);

let a = max.unwrap_or(10);               // value or a default
let b = max.map(|m| m * 2);              // Some(6)
let c = max.filter(|m| *m > 5);          // None
let d = max.is_some_and(|m| m > 2);      // true
let e = max.and_then(|m| m.checked_sub(5)); // None
```

`unwrap()` and `expect("...")` take the value out but **panic** on `None`. Use them only when a missing value would be a bug.

## 12. Let chains and `if let` guards

**Let chains** need Rust 1.88 or later and the 2024 edition. They join patterns and conditions with `&&`:

```rust
let input: Option<&str> = Some("42");

if let Some(text) = input
    && let Ok(n) = text.parse::<u32>()
    && n > 10
{
    println!("Large number: {n}");
}
```

The older way is to nest one `if let` inside another. `||` is not allowed in a chain.

**`if let` guards** need Rust 1.95 or later. They put a pattern test on a `match` arm:

```rust
match input {
    Some(text) if let Ok(n) = text.parse::<u32>() => println!("Number {n}"),
    Some(text) => println!("Text {text}"),
    None => println!("Nothing"),
}
```

Guarded arms do not count towards exhaustiveness.

## 13. Temporaries and locks

A value created inside the condition, such as a lock guard, is a *temporary*.

```rust
use std::sync::Mutex;

let data = Mutex::new(vec![1, 2, 3]);

if let Some(x) = data.lock().unwrap().first().copied() {
    println!("{x}");
} else {
    // 2024 edition: the lock is already released here
    data.lock().unwrap().push(4);
}
```

In the 2021 edition and earlier, the lock lives through the `else` block, so this code can deadlock. In both editions it is still held inside the first block. To release it sooner, store the result first:

```rust
let first = data.lock().unwrap().first().copied();
if let Some(x) = first {
    data.lock().unwrap().push(x);
}
```

## 14. Choosing the right tool

| Situation | Use |
|---|---|
| Several cases to handle | `match` |
| One case matters | `if let` |
| Exit early if it does not fit | `let ... else` |
| Loop while it fits | `while let` |
| Only need true or false | `matches!` |
| Default or transformation | `Option` / `Result` methods |
| Pass an error or `None` upward | `?` |

## 15. Common mistakes

| Mistake | Fix |
|---|---|
| `if Some(x) = value` | `if let Some(x) = value` |
| `if let value = Some(x)` | Pattern goes on the left |
| Using `x` after the block | Use it inside, or use `let ... else` |
| Expecting a pattern name to compare | Use `==` or a guard |
| Value moved unexpectedly | Match on `&value` |

## 16. Exercises

1. Print a nickname if `Option<&str>` holds one, otherwise print "friend".
2. Use `let ... else` to return early from a function when parsing a number fails.
3. Pop and add up every number in a vector using `while let`.

**Solutions**

```rust
// 1
fn greet(nick: Option<&str>) {
    if let Some(n) = nick {
        println!("Hi, {n}");
    } else {
        println!("Hi, friend");
    }
}

// 2
fn double(text: &str) {
    let Ok(n) = text.parse::<i32>() else {
        println!("Not a number");
        return;
    };
    println!("{}", n * 2);
}

// 3
fn sum(mut v: Vec<i32>) -> i32 {
    let mut total = 0;
    while let Some(n) = v.pop() {
        total += n;
    }
    total
}
```
---

I'll try candidate syntax against the current compiler and check which ideas have already been proposed.

I tried a batch of combinations on Rust 1.101, and stable rejects the ones below. Most obvious ideas have been raised before, so check where each stands before pitching it.

### Best ones to push

**1. `let else` chains.** Today this takes two statements.

```rust
let Some(user) = find_user(id) && user.active else { return; };
```

The `let else` RFC didn't include this, but deliberately tried to leave it possible for the future. I'd start here.

**2. `let ... else match`**, so you can see the value that failed to match:

```rust
let Ok(port) = text.parse::<u16>() else match {
    Err(e) => return Err(e.into()),
};
```

This is also listed as a future possibility in that RFC, so build on the existing discussion.

**3. `||` between `let`s**, where both sides bind the same names:

```rust
if let Some(id) = header_id() || let Some(id) = cookie_id() { /* use id */ }
```

The let chains RFC didn't propose this, but didn't rule it out.

### Raised before, not adopted

You'd need a new argument for these:

- **`x is Some(y)`** as a boolean expression has an open RFC from 2024. Add your use case there.
- **`if !let`** was in an early `let else` draft, which later changed syntax.
- **`for ... else` and `while ... else`** have been proposed as an RFC. A labeled block does the job today.
- **`for x in v if cond`** has come up on the forum. Use `.filter()`.
- **`break value` in `for` or `while`** has had its own Pre-RFC.
- **`let ... else if`** drew opposition from a language team member.
- **`return x if cond`** is one to skip, since the language team doesn't plan to add it.

### Already in progress

Test these and give feedback instead of proposing them. `try { }` blocks, `gen { }` blocks, `x.match { }` and matching a `String` against `"text"` all worked when I switched on their experimental feature flags. Guards inside patterns, like `Some(x if x > 0)`, have an RFC, but my simple test still failed with the flag on.

### How to suggest one

1. Search `rust-lang/rfcs` and internals.rust-lang.org, and read the language team's [Frequently Requested Changes](https://lang-team.rust-lang.org/frequently-requested-changes.html).
2. Post a Pre-RFC on internals.rust-lang.org with real code, today's workaround and the awkward cases (precedence, scoping, drop order).
3. If it gains support, open a pull request on rust-lang/rfcs.

Expect it to be slow. Let chains went from a first RFC in December 2017 to stable in June 2025.

I can draft a Pre-RFC for `let else` chains if you'd like.
I'll open the sqlx page first so the walkthrough matches what's really on it.

Don't read docs top to bottom like a book. Read them to answer specific questions, in this order. I'll use the sqlx page (version 0.9.1 in the copy I opened).

**1. Check the version.** Compare the version at the top of the page with the one in your `Cargo.lock`. `latest` may not be what you're using.

**2. Read the front page for rules.** Look for words like *must, panic, error, only, requires, default, precedence*. On sqlx you find:

- You need a runtime feature, because without one nearly any async function in the API will panic.
- TLS is opt-in. If your connection needs it and you didn't enable it, the connection attempt will return an error.
- `tls-rustls` only supports TLS revisions 1.2 and 1.3, so an old database server may fail to connect.

**3. Read the small labels and warnings.** A tag like `postgres` or `macros` beside an item means you need that feature flag to use it. The "Feature flags" link at the top lists them all. When you see **SEE DOCUMENTATION BEFORE USE**, as on `any`, open it before writing anything.

**4. Turn what you learned into setup.**

```toml
[dependencies]
sqlx = { version = "0.9", features = ["runtime-tokio", "tls-rustls", "postgres"] }
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
```

**5. Open only the items you need.** To fetch one value, you'd open `PgPool`, then `query_scalar`. On each item page, check:

- **The signature:** what goes in, what comes out, and what the trait bounds (`where ...`) demand.
- **The examples:** copy the smallest one and get it running.
- **Headings such as Errors, Panics and Safety:** these are your "don'ts".

**6. Write a tiny experiment.**

```rust
#[tokio::main]
async fn main() -> Result<(), sqlx::Error> {
    let url = std::env::var("DATABASE_URL").expect("set DATABASE_URL");
    let pool = sqlx::PgPool::connect(&url).await?;

    let n: i32 = sqlx::query_scalar("SELECT $1 + 1")
        .bind(41_i32)
        .fetch_one(&pool)
        .await?;

    println!("{n}");
    Ok(())
}
```

Then break it on purpose: remove a feature, or change `i32` to `String`. Reading the error teaches you what the docs meant.

**7. When the docs aren't enough,** follow the README, examples and FAQ linked at the top of the page. The `[Source]` link shows what the code really does.

**A note template** to fill in for any library:

| Question | sqlx answer |
|---|---|
| What must I enable? | Runtime, database driver, TLS if needed |
| What is supported? | PostgreSQL, MySQL, SQLite |
| What can fail? | Missing runtime (panic), TLS mismatch (error) |
| What needs care? | `any`, and SQL built from strings (see `AssertSqlSafe`) |

For practice, open the `query` function page and write down one thing it requires, one thing it returns and one thing to avoid.

A **trait** is an ability a type can have, such as "can be printed" or "can be copied". A **trait bound** is a requirement: *"you can use any type here, as long as it has this ability."*

```rust
use std::fmt::Display;

fn show<T: Display>(value: T) {
    println!("Value: {value}");
}
```

- `T` is a placeholder for some type.
- `: Display` is the trait bound. It says `T` must be printable with `{}`.

```rust
show(5);             // works: integers implement Display
show("hello");       // works: strings implement Display
show(vec![1, 2, 3]); // compile error: Vec doesn't implement Display
```

The bound protects both sides. The caller knows what they may pass in, and the function knows what it can do with it.

**The `where` form** means the same thing, and is easier to read when there are several requirements. `+` means "and".

```rust
fn show_twice<T>(value: T)
where
    T: Display + Clone,
{
    let copy = value.clone();
    println!("{value} {copy}");
}
```

**How to read one in library docs.** Here is a simplified, sqlx-style signature, not the exact one:

```rust
fn fetch_value<O>() -> O
where
    O: Decode + Type,
```

Read it as: "You choose the output type `O`, but sqlx must know how to decode it from the database (`Decode`) and which SQL type it matches (`Type`)." So `i32` or `String` work, but your own struct won't until it implements those traits, often with `#[derive(...)]`.

**When you see an error** like ``the trait bound `User: Display` is not satisfied``, it means: "`User` is missing the `Display` ability that this code requires." You then have three options:

1. Derive the trait, if it can be derived (`Display` can't).
2. Implement it yourself with `impl Display for User`.
3. Pass a different type that already has it.

On docs.rs, open a trait's page and look at **Implementors** (or **Implementations on Foreign Types**) to see which types already satisfy it.

That line fails because `show` requires `Display`, and `Vec` doesn't have it. You have two simple options.

**Print the whole vector with `Debug`**, which `Vec` does implement. Change the bound and use `{:?}`:

```rust
use std::fmt::Debug;

fn show_debug<T: Debug>(value: T) {
    println!("Value: {value:?}");
}

fn main() {
    show_debug(vec![1, 2, 3]); // Value: [1, 2, 3]
}
```

**Or keep `show` as it is** and pass the items one at a time, since each integer implements `Display`:

```rust
for n in vec![1, 2, 3] {
    show(n);
}
```

Use `Debug` for a quick look while developing, and the loop when you want to control what the output looks like.

You can't implement `Display` for `Vec` in your own code, but you can wrap it and get the same effect.

```rust
impl<T> std::fmt::Display for Vec<T> { /* ... */ } // compile error
```

**Why you can't: the orphan rule.** To implement a trait for a type, your crate must own the trait or the type (roughly speaking). `Display` and `Vec` both belong to the standard library. Without this rule, two libraries could each implement `Display` for `Vec` differently, and Rust wouldn't know which to use.

**Why the standard library doesn't:** `Display` is meant for user-facing output, and there's no single obvious way to show a list. It could be `1, 2, 3`, `[1, 2, 3]` or one item per line. `Debug` is for developers, so picking one format there is fine.

**The workaround** is to make your own type that holds the `Vec`. This is called the newtype pattern.

```rust
use std::fmt::{self, Display};

struct List(Vec<i32>);

impl Display for List {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, n) in self.0.iter().enumerate() {
            if i > 0 {
                write!(f, ", ")?;
            }
            write!(f, "{n}")?;
        }
        Ok(())
    }
}

fn show<T: Display>(value: T) {
    println!("Value: {value}");
}

fn main() {
    show(List(vec![1, 2, 3])); // Value: 1, 2, 3
}
```

`List` is yours, so you're allowed to implement `Display` for it and choose the format.
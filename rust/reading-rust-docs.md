# How to Read Rust Documentation
### A working guide, using sqlx 0.9.1 as the example

The program in Part 12 and the compiler error in Part 11 come from real runs with sqlx 0.9.1, Rust 1.97 and PostgreSQL 16. Shorter snippets are illustrations, and signatures marked "simplified" are trimmed for reading.

## Contents
1. The mental model
2. Where documentation lives
3. Anatomy of a docs.rs page
4. Versions and feature flags
5. The search method
6. Reading an item page
7. Reading signatures
8. Traits, generics and where methods hide
9. Finding the rules: must, don't, unsupported
10. Async, ownership and lifetimes in docs
11. Using the compiler as documentation
12. A complete real-world program
13. A repeatable workflow and checklists
14. Practice and glossary

---

## 1. The mental model

A library is a set of **types** and the **things you can do with them**. Documentation is a map of that, not a story.

```text
   YOUR GOAL                        "save a user in Postgres"
       |
       v
   +--------+    creates    +--------+    consumed by   +----------+
   | ENTRY  |-------------->| MIDDLE |----------------->|  RESULT  |
   | type   |               | type   |                  |  type    |
   +--------+               +--------+                  +----------+
   PgPoolOptions            Query                       Result<..>
   PgPool                   (.bind, .fetch_one)
```

Almost every task is: **get an entry value, build something, run it, handle the result.** When lost, ask which of those four you are missing.

Ask four questions of any API:

| Question | Where the answer is |
|---|---|
| How do I get one? | constructors: `new`, `connect`, `builder`, `default` |
| What can I do with it? | methods and trait implementations |
| What do I get back? | return type |
| What can go wrong? | `Result`, "Errors", "Panics", warnings |

## 2. Where documentation lives

```text
                     +-------------------+
                     |  Your question    |
                     +---------+---------+
          +------------+-------+-------+--------------+
          v            v               v              v
      "How do I     "Exact          "Show me a     "Why did it
       start?"       signature?"     whole app"     change?"
          |            |               |              |
       README       docs.rs        examples/      CHANGELOG
        FAQ         [Source]        tests/        GitHub issues
```

Locally, these work without the internet after dependencies are downloaded:

```bash
cargo doc --open        # docs for your project AND your exact dependency versions
rustup doc --std        # standard library
rustup doc --book       # The Rust Book
cargo tree -e features  # which features are really enabled
```

For databases there is a second set of rules: the **database manual**. sqlx docs explain Rust calls. PostgreSQL docs explain SQL, locking and types.

## 3. Anatomy of a docs.rs page

```text
+--------------------------------------------------------------+
| sqlx-0.9.1 v | Platform v | Feature flags | [ search ]       |  <- version, features
+----------------+---------------------------------------------+
| Sections       |  Crate sqlx                      [Source]   |  <- real code
|  Runtime       |  Intro text, rules, warnings                |  <- READ FIRST
|  TLS           |                                             |
| Crate Items    |  Modules      grouped by topic              |
|  Modules       |  Macros       name!(...)                    |
|  Macros        |  Structs      concrete types                |
|  Structs       |  Enums        one of several variants       |
|  Traits        |  Traits       abilities                     |
|  Functions     |  Functions    free-standing entry points    |
|  Type Aliases  |  Type Aliases short names for long types    |
|                |  Derive/Attribute Macros  #[...]            |
+----------------+---------------------------------------------+
```

How to read each kind:

- **Module:** a folder. Open it for a topic overview, such as `pool` or `types`. Module pages often hold the best explanations.
- **Struct:** look for constructors, then methods.
- **Enum:** look at the variants. For `Error`, this is the list of failures you can `match` on.
- **Trait:** look at required methods (to implement it), provided methods (free once implemented) and implementors.
- **Function:** read the signature and example.
- **Macro:** read the accepted syntax. A signature says little about a macro.
- **Type alias:** `PgPool` is `Pool<Postgres>`. Go to `Pool` for the methods.

Useful keys on docs.rs pages: `s` focuses search, `?` shows help. Search accepts names and also type shapes such as `-> Result`.

## 4. Versions and feature flags

**Version first.** Your code uses the version in `Cargo.lock`, not whatever `latest` shows.

```bash
grep -A1 'name = "sqlx"$' Cargo.lock
```

Then open `https://docs.rs/sqlx/<that version>/`. In Cargo, `0.9` means "at least 0.9.0, below 0.10.0". Before 1.0, a change in the middle number may break code. Blog posts written for 0.7 or 0.8 may not compile on 0.9.

**Features** are optional parts of a crate that are compiled only if you ask.

```text
            sqlx (core: Pool, query, Row, Error ...)
              |
   +----------+-----------+--------------+-------------+
   v          v           v              v             v
 runtime     TLS        driver         macros        extras
 -tokio     -rustls     postgres       query!        migrate
 -async-std -native-tls mysql          FromRow       uuid, chrono ...
                        sqlite         derive
 pick one   if needed   pick yours     if used       if used
```

If docs show an item but the compiler says it cannot be found, **check the feature tag first**. Each crate's "Feature flags" page lists them.

## 5. The search method

```text
 1. Say the goal in plain words      "get all users"
 2. Split into verb + noun           fetch / user
 3. Guess the library's words        query, fetch, row, all
 4. Scan one-line summaries          query_as: maps rows to Rust types
 5. Open it, find the return type    QueryAs
 6. Scan that type's methods         fetch_all
 7. Check the return type            Result<Vec<User>, Error>   done
```

When a search fails, change the angle:

| You searched | Try instead |
|---|---|
| the output (`Vec`) | the action (`fetch_all`) |
| your word (`save`) | database word (`execute`, `INSERT`) |
| a type name | the module page (`pool`, `types`) |
| nothing works | the `examples/` folder, searched for your SQL verb |

## 6. Reading an item page

```text
+------------------------------------------------+
| Signature            what goes in and out      |  2nd
| Summary line         what it does              |  1st
| Long description     behaviour, limits         |  4th
| # Examples           working usage             |  3rd
| # Errors / # Panics  failures                  |  5th
| # Safety             promises YOU must keep    |  always, if unsafe
| Implementations      methods on this type      |
| Trait Implementations  abilities it has        |
| Auto / Blanket Impls   mostly skim             |
+------------------------------------------------+
```

In examples, rustdoc may hide setup lines such as `use` or `fn main`. If a copied snippet fails, open `[Source]` or add the missing wrapper yourself. A `?` needs a function that returns `Result`.

## 7. Reading signatures

This is the real signature of `sqlx::query_as`:

```rust
pub fn query_as<'q, DB, O>(sql: impl SqlSafeStr)
    -> QueryAs<'q, DB, O, <DB as Database>::Arguments>
where
    DB: Database,
    O: for<'r> FromRow<'r, DB::Row>,
```

```text
 query_as < 'q , DB , O > ( sql: impl SqlSafeStr ) -> QueryAs<...>
    |       |    |    |            |                     |
  name      |    |    |       any type that is      what you get:
            |    |    |       safe to run as SQL    not rows yet!
            |    |    +-- your row type (User)
            |    +------- which database (Postgres)
            +------------ lifetime: how long borrowed data must live
```

Line by line:

- `impl SqlSafeStr`: any type implementing that trait. A string literal does. A `String` does not.
- `DB: Database`: you rarely write it. Rust infers it from the pool you pass later.
- `O: FromRow`: the output must be buildable from a row. `#[derive(sqlx::FromRow)]` does that.
- `for<'r>`: "this works for a row of any lifetime". It is safe to skim.
- `<DB as Database>::Arguments`: an **associated type**, meaning the type this database uses to hold bound values.

Note there is **no `async`** and no pool here. So this call only *describes* a query. Nothing runs until a `fetch` method is awaited.

Symbol table:

| Symbol | Meaning |
|---|---|
| `&self` | method borrows the value |
| `&mut self` | method may change it |
| `self` | method consumes it, so you cannot reuse it |
| `-> Self` | returns the same type, so calls chain (builders) |
| `Option<T>` | may be absent |
| `Result<T, E>` | may fail |
| `impl Trait` | some type with this ability |
| `dyn Trait` | type chosen at runtime, behind a pointer |
| `T: A + B` | needs both abilities |
| `'a` | a lifetime |
| `'static` | on a reference: valid for the whole program |

## 8. Traits, generics and where methods hide

A method may not be listed under the type's own methods. Look in this order:

```text
 value.method()
     |
     +--> 1. inherent methods          (impl Pool<DB>)
     +--> 2. trait implementations     (needs `use TheTrait;`)
     +--> 3. Deref target's methods    (wrapper forwards to inner)
     +--> 4. blanket implementations   (impl<T: X> Y for T)
```

Real sqlx cases:

- `row.get("name")` comes from the `Row` trait, so you need `use sqlx::Row;`. "Method not found" often means a missing `use`.
- `.execute(&pool)` works because `&Pool` implements the `Executor` trait.
- Inside a transaction you write `&mut *tx`. `Transaction` dereferences to the connection, and `*tx` reaches it.

```text
   tx : Transaction  --deref (*tx)-->  PgConnection  --&mut-->  usable as Executor
```

On a trait page, **Implementors** answers "which types can I pass here?".

## 9. Finding the rules: must, don't, unsupported

Search each page (Ctrl+F) for these words:

```text
 MUST      : must, require, need, ensure, before, only
 DON'T     : do not, avoid, never, deprecated, unsafe, injection
 FAILS     : error, panic, returns Err, timeout, cancel
 UNSUPPORTED: not supported, unsupported, only supports, limitation
 SURPRISES : note, warning, by default, however, if not
```

What this finds for sqlx:

| Category | Rule | Where |
|---|---|---|
| Must | Enable a runtime feature, or most async calls panic | crate front page |
| Must | Call `commit()`, or the transaction is rolled back on drop | `Transaction` |
| Don't | Build SQL with user input in `format!` | `SqlSafeStr` |
| Limit | `tls-rustls` supports only TLS 1.2 and 1.3 | TLS section |
| Fails | `fetch_one` errors with `RowNotFound` on zero rows | query methods, `Error` |
| Care | `any` driver is marked "see documentation" | front page |

**Silence is not support.** If the docs don't say it works, write a small test.

## 10. Async, ownership and lifetimes in docs

```text
 sqlx::query(..)      .bind(x)        .fetch_one(&pool)      .await        ?
      |                  |                  |                  |           |
   describe          add value         make a future      actually run   return
   (no I/O)          (no I/O)          (still waiting)     (I/O here)    on error
```

- A future does nothing until awaited.
- `async fn` in docs means the return type shown is what you get **after** `.await`.
- `bind` takes `self` and returns a new value, so chain it. Bind order matches `$1`, `$2`.
- A pool is cheap to `clone`: clones share the same connections. Create it once and pass it around.

## 11. Using the compiler as documentation

I added this line to the program:

```rust
let t = String::from("accounts");
sqlx::query(format!("SELECT * FROM {t}")).execute(&pool).await?;
```

Real output, trimmed:

```text
error[E0277]: dynamic SQL strings should be audited for possible injections
     sqlx::query(format!("SELECT * FROM {t}")).execute(&pool).await?;
                 ^^^^^^^^^^^^^^^^^^^^^^^^^^^^ dynamic SQL string
   = help: the trait `SqlSafeStr` is not implemented for `std::string::String`
   = note: prefer literal SQL strings with bind parameters or `QueryBuilder` ...
```

How to read an error:

```text
 error[E0277]   -> code;  run: rustc --explain E0277
 headline       -> what is wrong
 ^^^^^          -> where
 help / note    -> how to fix, and which docs page to open (SqlSafeStr)
```

Fix the **first** error first. Later ones are often side effects. Do not silence this one with `AssertSqlSafe` unless you have checked that no untrusted text can reach the string.

Experiment trick, to make the compiler tell you a type:

```rust
let x: () = sqlx::query("SELECT 1"); // error message prints the real type
```

## 12. A complete real-world program: money transfer

`Cargo.toml`

```toml
[package]
name = "bank"
version = "0.1.0"
edition = "2021"

[dependencies]
sqlx = { version = "0.9", features = ["runtime-tokio", "tls-rustls", "postgres", "macros"] }
tokio = { version = "1", features = ["macros", "rt-multi-thread"] }
thiserror = "2"
```

`src/main.rs`

```rust
use std::time::Duration;

use sqlx::postgres::PgPoolOptions;
use sqlx::{PgPool, Postgres, QueryBuilder};

#[derive(Debug, sqlx::FromRow)]
struct Account {
    id: i64,
    owner: String,
    balance_cents: i64,
}

#[derive(Debug, thiserror::Error)]
enum BankError {
    #[error("amount must be positive")]
    InvalidAmount,
    #[error("insufficient funds or unknown sender")]
    Rejected,
    #[error("unknown receiver")]
    UnknownReceiver,
    #[error(transparent)]
    Db(#[from] sqlx::Error),
}

async fn create_account(pool: &PgPool, owner: &str, cents: i64) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("INSERT INTO accounts (owner, balance_cents) VALUES ($1, $2) RETURNING id")
        .bind(owner)
        .bind(cents)
        .fetch_one(pool)
        .await
}

async fn find_account(pool: &PgPool, id: i64) -> Result<Option<Account>, sqlx::Error> {
    sqlx::query_as("SELECT id, owner, balance_cents FROM accounts WHERE id = $1")
        .bind(id)
        .fetch_optional(pool)
        .await
}

async fn transfer(pool: &PgPool, from: i64, to: i64, cents: i64) -> Result<(), BankError> {
    if cents <= 0 {
        return Err(BankError::InvalidAmount);
    }
    let mut tx = pool.begin().await?;

    let debit = sqlx::query(
        "UPDATE accounts SET balance_cents = balance_cents - $1
         WHERE id = $2 AND balance_cents >= $1",
    )
    .bind(cents)
    .bind(from)
    .execute(&mut *tx)
    .await?;
    if debit.rows_affected() != 1 {
        return Err(BankError::Rejected); // dropping `tx` rolls back
    }

    let credit = sqlx::query("UPDATE accounts SET balance_cents = balance_cents + $1 WHERE id = $2")
        .bind(cents)
        .bind(to)
        .execute(&mut *tx)
        .await?;
    if credit.rows_affected() != 1 {
        return Err(BankError::UnknownReceiver);
    }

    tx.commit().await?;
    Ok(())
}

async fn search(pool: &PgPool, owner: Option<&str>, min: Option<i64>) -> Result<Vec<Account>, sqlx::Error> {
    let mut qb: QueryBuilder<Postgres> =
        QueryBuilder::new("SELECT id, owner, balance_cents FROM accounts WHERE TRUE");
    if let Some(owner) = owner {
        qb.push(" AND owner = ").push_bind(owner);
    }
    if let Some(min) = min {
        qb.push(" AND balance_cents >= ").push_bind(min);
    }
    qb.push(" ORDER BY id");
    qb.build_query_as().fetch_all(pool).await
}

#[tokio::main]
async fn main() -> Result<(), BankError> {
    let url = std::env::var("DATABASE_URL").expect("set DATABASE_URL");
    let pool = PgPoolOptions::new()
        .max_connections(5)
        .acquire_timeout(Duration::from_secs(3))
        .connect(&url)
        .await?;

    sqlx::raw_sql(
        "DROP TABLE IF EXISTS accounts;
         CREATE TABLE accounts (
             id            BIGSERIAL PRIMARY KEY,
             owner         TEXT   NOT NULL,
             balance_cents BIGINT NOT NULL CHECK (balance_cents >= 0)
         );",
    )
    .execute(&pool)
    .await?;

    let asha = create_account(&pool, "Asha", 10_000).await?;
    let ravi = create_account(&pool, "Ravi", 500).await?;

    transfer(&pool, asha, ravi, 2_500).await?;
    match transfer(&pool, ravi, asha, 99_999).await {
        Err(e) => println!("transfer refused: {e}"),
        Ok(()) => println!("unexpected success"),
    }
    match transfer(&pool, asha, 999, 100).await {
        Err(e) => println!("transfer refused: {e}"),
        Ok(()) => println!("unexpected success"),
    }

    println!("{:?}", find_account(&pool, asha).await?);
    for a in search(&pool, None, Some(1_000)).await? {
        println!("{} {} {}", a.id, a.owner, a.balance_cents);
    }

    pool.close().await;
    Ok(())
}
```

Run it against a **throwaway database**, because it drops the `accounts` table:

```bash
DATABASE_URL=postgres://user:password@localhost/testdb cargo run
```

Output from my run:

```text
transfer refused: insufficient funds or unknown sender
transfer refused: unknown receiver
Some(Account { id: 1, owner: "Asha", balance_cents: 7500 })
1 Asha 7500
2 Ravi 3000
```

### How the transaction works

```text
 begin
   |
   v
 debit sender (only if balance >= amount) --0 rows--> return Err --+
   |                                                              |
   v                                                              v
 credit receiver -------------------------0 rows--> return Err --> tx dropped
   |                                                              |
   v                                                              v
 commit  => both changes saved                        ROLLBACK => nothing saved
```

### Which doc fact shaped each decision

| Code | Reason |
|---|---|
| `PgPoolOptions` | need to set limits and a timeout, which plain `connect` doesn't expose |
| `raw_sql` | two statements at once |
| `query_scalar` + `RETURNING id` | one column back |
| `fetch_optional` | a missing account is normal, not an error |
| `execute` + `rows_affected` | an UPDATE matching nothing is **not** an error |
| `balance_cents >= $1` in SQL | check and update in one step, so two transfers can't both spend the money |
| `i64` cents | maps to `BIGINT`; floats are unsafe for money |
| `QueryBuilder` + `push_bind` | optional filters without pasting values into SQL |
| `thiserror` | separates business refusals from database failures |

For production, also consider migrations instead of `CREATE TABLE`, retries for deadlocks (two opposite transfers can deadlock), and a unique request id so a retry doesn't pay twice.

### Runtime queries and checked macros

```text
 query()/query_as()   SQL checked when it RUNS      no database needed to compile
 query!()/query_as!() SQL checked when you COMPILE  needs DATABASE_URL, or saved
                                                    data from `cargo sqlx prepare`
```

Start with the functions. Move to macros when your schema settles.

## 13. A repeatable workflow and checklists

```text
 GOAL -> VERSION -> FRONT PAGE -> FEATURES -> FIND ITEM -> EXAMPLE
                                                              |
        NOTES <- TEST FAILURES <- READ ERRORS/PANICS <- RUN SMALLEST CODE
          |
          +--> back to GOAL for the next piece
```

Before coding:

- Which version am I on?
- Which features do I need?
- What is the entry type?

For each call:

- What goes in, and is it borrowed or consumed?
- What comes back after `.await`?
- What happens with zero rows, many rows, bad input, or a lost connection?

One-page note per library:

```text
 Library / version :
 Features          :
 Entry point       :
 5 calls I use     :
 Must              :
 Never             :
 Surprises         :
```

**When to stop reading:** when you can write the call and say how it fails. You don't need to know the whole crate.

## 14. Practice and glossary

Try each using only the docs:

1. Count the accounts. (Hint: one column. What Rust type is `COUNT(*)`?)
2. Stream rows one at a time. (Hint: the method named just `fetch`.)
3. Handle a duplicate owner after adding `UNIQUE`. (Hint: `Error::Database`.)
4. Set a minimum number of pool connections. (Hint: `PoolOptions`.)

| Term | Meaning |
|---|---|
| Crate | a Rust library or program |
| Feature | optional part you switch on |
| Trait | an ability a type can have |
| Trait bound | a required ability |
| Generic | placeholder type |
| Associated type | a type chosen by a trait implementation |
| Lifetime | how long a borrow stays valid |
| Future | work that runs when awaited |
| Pool | reusable set of connections |
| Transaction | changes that succeed or fail together |

This guide covers the reading method and the sqlx pieces used here. It doesn't cover all of Rust or all of sqlx; use the same method for migrations, streaming, custom types and testing.

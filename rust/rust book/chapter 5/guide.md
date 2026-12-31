I'll read the chapter and its subsections first, then build the project and run it. Your theme line leaves the choice open, so I'm going with a **library**.

The chapter and all three subsections opened. Now I'll build the project.

I read the chapter and its three subsections and built `library_desk`, using a library theme since you left the choice open. It builds and `cargo test` passes (9 tests). Clippy and the format check are clean. I also uncommented each compile-time mistake one at a time, and each failed as its comment says. The files are below and in `library_desk.zip`.

**Edition:** 2024, tested with Rust 1.100.1. `rust-version = "1.85"` is set, but I didn't test on 1.85. **Dependencies:** none.

**Structure:** a library with one module per subsection, plus a small binary so you can see printed and `dbg!` output. There are unit tests beside the code and one integration test that uses the library as an outside caller. No external crate is needed.

## 1. Concept checklist

The third number is my own item label; the book only numbers down to 5.3.

**5.0 Introduction**
- 5.0.1 Structs group related, named values
- 5.0.2 Structs create new types that the compiler checks

**5.1 Defining and instantiating structs**
- 5.1.1 Definition
- 5.1.2 Instantiation
- 5.1.3 Field access and whole-instance mutability
- 5.1.4 Returning an instance from a function
- 5.1.5 Field init shorthand
- 5.1.6 Struct update syntax
- 5.1.7 Move versus `Copy` during update
- 5.1.8 Tuple structs
- 5.1.9 Accessing and destructuring tuple structs
- 5.1.10 Unit-like structs
- 5.1.11 Ownership of struct data

**5.2 An example program**
- 5.2.1 Separate variables
- 5.2.2 Refactoring with tuples
- 5.2.3 Refactoring with structs
- 5.2.4 Borrowing a struct
- 5.2.5 `#[derive(Debug)]`
- 5.2.6 `{:?}`
- 5.2.7 `{:#?}`
- 5.2.8 No automatic `Display`
- 5.2.9 `dbg!`

**5.3 Method syntax**
- 5.3.1 `impl` blocks
- 5.3.2 `&self` and `self: &Self`
- 5.3.3 `&mut self`
- 5.3.4 `self`
- 5.3.5 Method call syntax
- 5.3.6 Getters with the same name as a field
- 5.3.7 Methods with more parameters
- 5.3.8 Automatic referencing and dereferencing
- 5.3.9 Associated functions and `::`
- 5.3.10 The `new` convention
- 5.3.11 `Self`
- 5.3.12 Multiple `impl` blocks

## 2. Folder structure

```
library_desk/
├── Cargo.toml
├── src/
│   ├── lib.rs
│   ├── main.rs
│   ├── book.rs     (5.1)
│   ├── shelf.rs    (5.2)
│   └── desk.rs     (5.3)
└── tests/
    └── front_desk.rs
```

## 3. Files

Cargo generates `Cargo.lock` itself, so I haven't printed it.

### `library_desk/Cargo.toml`
```toml
[package]
name = "library_desk"
version = "0.1.0"
edition = "2024"
rust-version = "1.85"

[dependencies]
```

### `library_desk/src/lib.rs`
```rust
//! A small library front desk that teaches Chapter 5 (structs).
//!
//! [5.0.1] A struct names a group of related values, so code says what it means.
//! [5.0.2] Each struct is also a new type, so the compiler rejects mix-ups.

// Later chapter (7): modules and `pub`. Used to keep one file per section.
pub mod book; // Section 5.1
pub mod desk; // Section 5.3
pub mod shelf; // Section 5.2
```

### `library_desk/src/book.rs`
```rust
//! Section 5.1: defining and instantiating structs.

// [5.1.1] Definition: named fields show what each value means.
// [5.1.11] The fields are owned (`String`, not `&str`), so a `Book` stays
// valid for as long as it exists and never depends on someone else's text.
pub struct Book {
    pub title: String,
    pub author: String,
    pub pages: u32,
    pub available: bool,
}

// MISTAKE(E0106): a reference field needs a lifetime (Chapter 10).
// struct BorrowedBook { title: &str }

// MISTAKE (no error code, syntax error): one field cannot be `mut`.
// Mutability belongs to the whole binding, not to the type.
// struct Loan { mut days: u32 }

// [5.1.8] Tuple structs: a distinct type when field names would add nothing.
// Both wrap a `u32`, yet a member number can never be passed as a shelf number.
pub struct MemberId(pub u32);
pub struct ShelfNumber(pub u32);

// [5.1.10] Unit-like struct: no data. It is a type used as a marker;
// later you can give it behavior (traits, Chapter 10).
pub struct ClosedStacks;

// [5.1.5] Field init shorthand: `title` means `title: title`,
// which avoids repeating names that already match.
// [5.1.4] The struct is the last expression, so the function returns it.
pub fn new_book(title: String, author: String, pages: u32) -> Book {
    Book {
        title,
        author,
        pages,
        available: true,
    }
}

// [5.1.6] Struct update syntax: state only what differs.
// [5.1.7] `..original` moves `author` (a `String`) and copies `pages` and
// `available`. We take `original` by value because part of it is given away.
pub fn sequel(original: Book, title: String) -> Book {
    Book { title, ..original }
}

pub fn walkthrough() {
    let first = new_book(String::from("Dune"), String::from("Herbert"), 412);

    // [5.1.2] Instantiate with `key: value` pairs, in any order.
    // Every field is required, so no value is ever left uninitialized.
    let second = Book {
        pages: 256,
        available: true,
        title: String::from("Emma"),
        author: String::from("Austen"),
    };

    // MISTAKE(E0063): a field is missing.
    // let bad = Book { title: String::new(), author: String::new(), pages: 1 };

    // [5.1.3] Dot notation reads a field.
    let _pages = second.pages;

    // MISTAKE(E0594): `second` is not `mut`, so no field can change.
    // second.pages = 300;

    let third = sequel(first, String::from("Dune Messiah"));

    // [5.1.7] `pages` is `Copy`, so it is still readable after the move.
    let _still_fine = first_pages_of(&third);

    // MISTAKE(E0382): `first` was moved into `sequel`.
    // let _gone = first.title;

    // MISTAKE(E0308): right data, wrong type.
    // let _shelf: ShelfNumber = MemberId(7);
}

fn first_pages_of(book: &Book) -> u32 {
    book.pages
}

// [5.1.9] Tuple struct fields: destructure with the type name, or use `.0`.
pub fn location_label(member: &MemberId, shelf: ShelfNumber) -> String {
    let ShelfNumber(row) = shelf;
    // Later chapter (8): `format!` builds a `String`.
    format!("member {} -> shelf {}", member.0, row)
}

// [5.1.3] A `&mut` borrow lets us change a field without taking the book.
pub fn check_out(book: &mut Book) {
    book.available = false;
}

// Later chapter (11): tests.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shorthand_fills_fields() {
        let book = new_book(String::from("Emma"), String::from("Austen"), 256);
        assert_eq!(book.title, "Emma");
        assert_eq!(book.author, "Austen");
        assert!(book.available);
    }

    #[test]
    fn update_syntax_keeps_the_rest() {
        let mut first = new_book(String::from("Dune"), String::from("Herbert"), 412);
        check_out(&mut first);
        let next = sequel(first, String::from("Dune Messiah"));
        assert_eq!(next.title, "Dune Messiah");
        assert_eq!(next.author, "Herbert");
        assert_eq!(next.pages, 412);
        assert!(!next.available);
    }

    #[test]
    fn tuple_structs_unpack() {
        let label = location_label(&MemberId(7), ShelfNumber(3));
        assert_eq!(label, "member 7 -> shelf 3");
        let _marker = ClosedStacks;
    }
}
```

### `library_desk/src/shelf.rs`
```rust
//! Section 5.2: refactoring "how much room does a shelf have?"

// [5.2.1] Separate variables: nothing says these two numbers belong together.
pub fn capacity_loose(rows: u32, books_per_row: u32) -> u32 {
    rows * books_per_row
}

// [5.2.2] A tuple groups them, but `.0` and `.1` do not say which is which.
// MISTAKE (runtime, no compile error): passing (books_per_row, rows) gives the
// same product here, but `row_width_tuple` would silently return the wrong one.
pub fn capacity_tuple(shelf: (u32, u32)) -> u32 {
    shelf.0 * shelf.1
}

pub fn row_width_tuple(shelf: (u32, u32)) -> u32 {
    shelf.1
}

// [5.2.3] A struct names the whole and the parts.
// [5.2.5] `derive(Debug)` opts in to developer-facing printing.
#[derive(Debug)]
pub struct Shelf {
    pub rows: u32,
    pub books_per_row: u32,
}

// [5.2.4] Borrow with `&`: we only read, so the caller should keep the shelf.
// MISTAKE (runtime): a huge product overflows `u32` (Chapter 3). It panics in
// a debug build and wraps around in a default release build.
pub fn capacity(shelf: &Shelf) -> u32 {
    shelf.rows * shelf.books_per_row
}

// [5.2.6] `{:?}` prints on one line.
pub fn describe(shelf: &Shelf) -> String {
    format!("{shelf:?}")
}

// [5.2.7] `{:#?}` prints one field per line, easier to read for big structs.
pub fn describe_pretty(shelf: &Shelf) -> String {
    format!("{shelf:#?}")
}

pub fn walkthrough() {
    let shelf = Shelf {
        rows: 4,
        books_per_row: 30,
    };

    // [5.2.8] No automatic `Display`: there is no single obvious way to show
    // a struct to an end user, so Rust does not guess.
    // MISTAKE(E0277): `{}` needs `Display`.
    // println!("{shelf}");

    // MISTAKE(E0277): `{:?}` needs `Debug`.
    // struct Bare; println!("{:?}", Bare);

    // [5.2.9] `dbg!` prints file, line, expression and value to stderr.
    // It takes ownership and hands the value back, so we lend it `&shelf`.
    dbg!(&shelf);

    // MISTAKE(E0382): `dbg!(shelf)` moves the shelf.
    // dbg!(shelf); capacity(&shelf);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_designs_agree() {
        let shelf = Shelf {
            rows: 4,
            books_per_row: 30,
        };
        assert_eq!(capacity_loose(4, 30), 120);
        assert_eq!(capacity_tuple((4, 30)), 120);
        assert_eq!(capacity(&shelf), 120);
    }

    #[test]
    fn swapped_tuple_is_silently_wrong() {
        assert_eq!(row_width_tuple((30, 4)), 4);
    }

    #[test]
    fn debug_formats() {
        let shelf = Shelf {
            rows: 1,
            books_per_row: 2,
        };
        assert_eq!(describe(&shelf), "Shelf { rows: 1, books_per_row: 2 }");
        assert_eq!(
            describe_pretty(&shelf),
            "Shelf {\n    rows: 1,\n    books_per_row: 2,\n}"
        );
    }
}
```

### `library_desk/src/desk.rs`
```rust
//! Section 5.3: methods and associated functions.

#[derive(Debug)]
pub struct Member {
    name: String, // private, so outside code must use the getter
    loans: u32,
    limit: u32,
}

// [5.3.1] `impl` gathers a type's behavior in one place, next to its data.
impl Member {
    // [5.3.9] Associated function: no `self`, because no member exists yet.
    // [5.3.10] `new` is only a naming convention, not a keyword.
    // [5.3.11] `Self` means `Member`, so renaming the type needs fewer edits.
    pub fn new(name: String) -> Self {
        Self {
            name,
            loans: 0,
            limit: 3,
        }
    }

    // [5.3.9] A second constructor with a name that states its intent.
    pub fn staff(name: String) -> Self {
        Self {
            limit: 10,
            ..Self::new(name)
        }
    }

    // [5.3.2] `&self` is short for `self: &Self`: read without taking.
    // [5.3.6] A getter may share its field's name. Parentheses tell them
    // apart, and callers can read the name but not change it.
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn loans(&self) -> u32 {
        self.loans
    }

    // [5.3.3] `&mut self`: the method changes this member.
    pub fn borrow_book(&mut self) -> bool {
        if self.loans >= self.limit {
            return false;
        }
        self.loans += 1;
        true
    }

    // [5.3.4] `self`: consumes the member, so a closed account cannot be
    // used again. The compiler enforces that.
    pub fn close(self) -> String {
        format!("closed account of {}", self.name)
    }
}

// [5.3.12] Several `impl` blocks are allowed. Not needed here, but common
// later with generics and traits (Chapter 10).
impl Member {
    // [5.3.7] More parameters follow `self`. `other` is borrowed, not taken.
    pub fn has_more_loans_than(&self, other: &Member) -> bool {
        self.loans > other.loans
    }
}

pub fn walkthrough() {
    let ana = Member::new(String::from("Ana")); // [5.3.9] called with `::`
    let mut ben = Member::staff(String::from("Ben"));

    // [5.3.5] Method syntax. [5.3.8] Rust adds `&mut` or `&` to match `self`,
    // which is why there is no `->` operator. These two calls are the same.
    ben.borrow_book();
    #[allow(clippy::needless_borrow)] // written out to show what Rust does
    (&mut ben).borrow_book();

    // [5.3.8] It also dereferences: no `(*by_ref).name()` needed.
    let by_ref = &&ana;
    let _ = by_ref.name();

    // MISTAKE(E0596): `ana` is not `mut`, so `&mut self` is refused.
    // ana.borrow_book();

    // MISTAKE(E0599): `new` has no `self`, so it is not a method.
    // ana.new(String::from("Cy"));

    let _receipt = ana.close();

    // MISTAKE(E0382): `close` consumed `ana`.
    // ana.loans();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limit_is_enforced() {
        let mut ana = Member::new(String::from("Ana"));
        assert!(ana.borrow_book());
        assert!(ana.borrow_book());
        assert!(ana.borrow_book());
        assert!(!ana.borrow_book());
        assert_eq!(ana.loans(), 3);
    }

    #[test]
    fn staff_get_a_higher_limit() {
        let mut ben = Member::staff(String::from("Ben"));
        for _ in 0..10 {
            assert!(ben.borrow_book()); // `for` is from Chapter 3
        }
        assert!(!ben.borrow_book());
    }
}
```

### `library_desk/src/main.rs`
```rust
use library_desk::book::{self, ClosedStacks, MemberId, ShelfNumber};
use library_desk::desk::{self, Member};
use library_desk::shelf::{self, Shelf};

fn main() {
    // 5.1: structs as data
    let mut dune = book::new_book(String::from("Dune"), String::from("Herbert"), 412);
    book::check_out(&mut dune);
    println!(
        "{} by {}, {} pages, available: {}",
        dune.title, dune.author, dune.pages, dune.available
    );
    let next = book::sequel(dune, String::from("Dune Messiah"));
    println!("next in series: {}", next.title);
    println!("{}", book::location_label(&MemberId(7), ShelfNumber(3)));
    let _restricted = ClosedStacks;

    // 5.2: Debug output
    let shelf = Shelf {
        rows: 4,
        books_per_row: 30,
    };
    println!("capacity: {}", shelf::capacity(&shelf));
    println!("{}", shelf::describe(&shelf));
    println!("{}", shelf::describe_pretty(&shelf));

    // 5.3: methods
    let mut ana = Member::new(String::from("Ana"));
    let ben = Member::staff(String::from("Ben"));
    ana.borrow_book();
    println!(
        "{} has {} loan(s); more than {}? {}",
        ana.name(),
        ana.loans(),
        ben.name(),
        ana.has_more_loans_than(&ben)
    );
    println!("{}", ana.close());

    // Run each module's walkthrough (`dbg!` prints to stderr).
    book::walkthrough();
    shelf::walkthrough();
    desk::walkthrough();
}
```

### `library_desk/tests/front_desk.rs`
```rust
// Integration test: uses the library from outside, as a real caller would.
// (Test organization is Chapter 11.)
use library_desk::desk::Member;

#[test]
fn a_visit_to_the_desk() {
    let mut ana = Member::new(String::from("Ana"));
    let ben = Member::new(String::from("Ben"));

    assert!(ana.borrow_book());
    assert!(ana.has_more_loans_than(&ben));
    assert_eq!(ana.close(), "closed account of Ana");

    // MISTAKE (compile error E0616 if uncommented): the field is private.
    // let _ = ben.name;
}
```

## 4. Commands

```bash
cd library_desk
cargo build
cargo test
cargo run
cargo clippy --all-targets   # optional lint
cargo fmt --check            # optional format check
```

## 5. Exercises

1. **Easy:** Add a `year: u32` field to `Book`. Before fixing anything, run `cargo build` and explain each error.
2. **Easy to medium:** Derive `Debug` for `Book`, then print one with `{:?}`, `{:#?}` and `dbg!`. Note which output goes to stderr.
3. **Medium:** Add `Member::return_book(&mut self) -> bool`. It must return `false` when there are no loans. Write tests for both cases.
4. **Hard:** Add `transfer_loan(&mut self, other: &mut Member) -> bool`. It moves one loan only if `self` has one and `other` is under the limit; otherwise neither changes. Test all three outcomes, then try `ana.transfer_loan(&mut ana)` and explain the compiler's error.

## 6. Summary table

| Concept | File | One-line explanation |
|---|---|---|
| 5.0.1 Grouping | `lib.rs` | Names related values as one thing |
| 5.0.2 New types | `lib.rs` | The compiler stops mix-ups |
| 5.1.1 Definition | `book.rs` | Lists field names and types |
| 5.1.2 Instantiation | `book.rs` | Every field gets a value |
| 5.1.3 Access, mutability | `book.rs` | Dot notation; `mut` covers the whole value |
| 5.1.4 Returning a struct | `book.rs` | The last expression is returned |
| 5.1.5 Init shorthand | `book.rs` | Skips repeated names |
| 5.1.6 Update syntax | `book.rs` | Takes remaining fields from another value |
| 5.1.7 Move vs `Copy` | `book.rs` | `String` moves, integers and `bool` copy |
| 5.1.8 Tuple structs | `book.rs` | Distinct types without field names |
| 5.1.9 Destructuring | `book.rs` | Unpack by type name or index |
| 5.1.10 Unit-like struct | `book.rs` | A type with no data |
| 5.1.11 Owned data | `book.rs` | The struct owns its text |
| 5.2.1 Loose variables | `shelf.rs` | Relationship is not expressed |
| 5.2.2 Tuples | `shelf.rs` | Grouped but unnamed |
| 5.2.3 Structs | `shelf.rs` | Grouped and named |
| 5.2.4 Borrowing | `shelf.rs` | Read without taking ownership |
| 5.2.5 `derive(Debug)` | `shelf.rs` | Opts in to debug printing |
| 5.2.6 `{:?}` | `shelf.rs` | One-line output |
| 5.2.7 `{:#?}` | `shelf.rs` | Multi-line output |
| 5.2.8 No `Display` | `shelf.rs` | Rust won't guess a user format |
| 5.2.9 `dbg!` | `shelf.rs` | Shows location and value on stderr |
| 5.3.1 `impl` | `desk.rs` | Keeps behavior with its type |
| 5.3.2 `&self` | `desk.rs` | Reads the instance |
| 5.3.3 `&mut self` | `desk.rs` | Changes the instance |
| 5.3.4 `self` | `desk.rs` | Consumes the instance |
| 5.3.5 Method syntax | `desk.rs` | `value.method()` |
| 5.3.6 Getters | `desk.rs` | Read-only access to a private field |
| 5.3.7 Parameters | `desk.rs` | Extra inputs follow `self` |
| 5.3.8 Auto-referencing | `desk.rs` | Rust adds `&`, `&mut` or `*` |
| 5.3.9 Associated functions | `desk.rs` | No `self`; called with `::` |
| 5.3.10 `new` | `desk.rs` | A convention only |
| 5.3.11 `Self` | `desk.rs` | Alias for the `impl` type |
| 5.3.12 Multiple `impl` | `desk.rs` | Methods may be split across blocks |

Sources:
- [Chapter 5 introduction](https://doc.rust-lang.org/book/ch05-00-structs.html)
- [5.1 Defining and Instantiating Structs](https://doc.rust-lang.org/book/ch05-01-defining-structs.html)
- [5.2 An Example Program Using Structs](https://doc.rust-lang.org/book/ch05-02-example-structs.html)
- [5.3 Method Syntax](https://doc.rust-lang.org/book/ch05-03-method-syntax.html)
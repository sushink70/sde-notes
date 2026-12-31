I'll start by reading the chapter and its subsections, then build the project and try to compile and test it.

The chapter and all three subsections loaded. Next I'll check for a Rust toolchain so the project can actually be built and tested.

A toolchain is available from the Ubuntu packages. I'll install it and write the project.

I built a runnable Cargo project with a **library front desk** theme (I picked it, since you allowed "you choose"). With Rust 1.97.1, it builds, all 9 tests pass, `cargo run` works, and Clippy reports no warnings. I also uncommented each compile-time mistake one at a time and got the stated error code. The files are below and also in `library_desk.zip`.

## 1. Concept checklist by section

I read the chapter introduction and all three subsections.

**6: Enums and Pattern Matching** (introduction) and summary
- C1. Enums create custom types with a fixed set of values, which gives type safety.

**6.1: Defining an Enum** (including the `Option` enum)
- C2. Defining an enum and its variants
- C3. `::` namespacing, with all variants sharing one type
- C4. An enum stored in a struct beside its data
- C5. Data stored directly in variants
- C6. Variant names as constructor functions
- C7. Variants with different types and amounts of data
- C8. Structs and other enums inside variants
- C9. The standard library's `IpAddr`, and defining your own without conflict
- C10. Unit, struct-like and tuple-like variants, compared with separate structs
- C11. Methods on enums with `impl` and `self`
- C12. `Option<T>` instead of null, with `Some` and `None` in the prelude
- C13. `<T>`, type inference, and annotating `None`
- C14. `Option<T>` and `T` are different types, and `Option` has methods

**6.2: The `match` Control Flow Construct**
- C15. Arms, patterns and checking them in order
- C16. `match` as an expression
- C17. Multi-line arms
- C18. Patterns that bind to values
- C19. Matching `Option<T>`
- C20. Exhaustiveness
- C21. Named catch-all, which goes last
- C22. The `_` placeholder
- C23. `_ => ()`

**6.3: `if let` and `let...else`**
- C24. `if let`
- C25. Its trade-off: no exhaustiveness check
- C26. `if let ... else`
- C27. Nested logic, or `if let` that produces a value or returns early
- C28. `let...else` and the "happy path"

## 2. Folder structure

```text
library_desk/
├── Cargo.toml
├── .gitignore
├── src/
│   ├── lib.rs
│   ├── defining.rs    # 6.1 enums
│   ├── absence.rs     # 6.1 Option
│   ├── matching.rs    # 6.2
│   ├── concise.rs     # 6.3
│   └── main.rs
└── tests/
    └── chapter6.rs
```

I chose a **library crate plus a small binary**. The library holds the lessons so tests can call them, and `main.rs` shows them running. There is one module per topic so you can read in chapter order. Modules (chapter 7) and tests (chapter 11) come later in the book and are labeled.

- **Edition:** 2024 (Rust 1.85 or newer)
- **Dependencies:** none

## 3. Files

### `library_desk/Cargo.toml`
```toml
[package]
name = "library_desk"
version = "0.1.0"
edition = "2024" # needs Rust 1.85 or newer

[dependencies]
# None: everything in chapter 6 is in the language or the standard library.
```

### `library_desk/.gitignore`
```text
/target
```

### `library_desk/src/lib.rs`
```rust
//! A library front desk that teaches chapter 6: Enums and Pattern Matching.
//!
//! LATER CHAPTER (7): `mod` and `pub` split the code into one file per topic.

pub mod absence; // 6.1, the `Option` enum
pub mod concise; // 6.3, `if let` and `let...else`
pub mod defining; // 6.1, defining enums
pub mod matching; // 6.2, `match`
```

### `library_desk/src/defining.rs`
```rust
//! 6.1 Defining an Enum

// 6.1: An enum lists every possible variant of one type.
// WHY: an item is a book OR a DVD, never both, and never anything else.
//
// LATER CHAPTERS (5 appendix / 10): `derive` generates code so values can be
// printed with `{:?}` (Debug) and compared in tests (PartialEq).
#[derive(Debug, PartialEq)]
pub enum MediaKind {
    Book,
    Dvd,
}

// 6.1: Both variants have the SAME type, `MediaKind`.
// WHY: one function can accept either of them.
pub fn shelving_area(kind: MediaKind) -> &'static str {
    // `&'static str` is text built into the program (lifetimes: chapter 10).
    match kind {
        MediaKind::Book => "stacks",
        MediaKind::Dvd => "media corner",
    }
}

// MISTAKE (E0425): variants are namespaced, so the bare name is not in scope.
// pub fn bad_kind() -> MediaKind { Book }

// 6 (Summary): a custom type means only valid values can be passed in.
// MISTAKE (E0308): a string is not a `MediaKind`, even if it says "book".
// pub fn bad_area() -> &'static str { shelving_area("book") }

// 6.1: An enum stored beside its data in a struct (like Listing 6-1).
// WHY show it: it works, but the next enum says the same thing more directly.
pub struct CatalogueCard {
    pub kind: MediaKind,
    pub title: String,
}

// 6.1: Data lives directly inside each variant.
// WHY: no wrapper struct, and the title cannot be separated from its kind.
#[derive(Debug, PartialEq)]
pub enum Item {
    Book(String),
    Dvd(String),
}

// 6.1: Each variant name is also a constructor function.
// WHY it matters: `Item::Book` can be used wherever a function is expected.
pub fn new_book(title: &str) -> Item {
    let make: fn(String) -> Item = Item::Book; // `fn` pointer type: chapter 20
    make(String::from(title))
}

// MISTAKE (E0308): the variant wants a `String`, not a `&str`.
// pub fn bad_book() -> Item { Item::Book("Emma") }

// 6.1: Variants may hold different types and different amounts of data.
// WHY: a struct would force every shelf mark to have the same fields.
#[derive(Debug, PartialEq)]
pub enum ShelfMark {
    Dewey(u16, u16), // class and decimal part, e.g. 823 and 7
    Archive(String), // free-form box label
}

// 6.1: Any kind of data can go in a variant, including structs and enums.
#[derive(Debug, PartialEq)]
pub struct DamageReport {
    pub pages_torn: u32,
}

#[derive(Debug, PartialEq)]
pub enum Condition {
    Good,
    Damaged(DamageReport), // a struct inside a variant
}

#[derive(Debug, PartialEq)]
pub enum Event {
    Borrowed(MediaKind), // an enum inside a variant
    Returned(Condition), // an enum that itself holds a struct
}

// 6.1: The standard library defines `IpAddr`. Ours does not clash with it,
// because we never bring `std::net::IpAddr` into scope.
// The library's catalogue terminals need network addresses.
// The real one puts a struct in each variant: V4(Ipv4Addr), V6(Ipv6Addr).
#[derive(Debug, PartialEq)]
pub enum IpAddr {
    V4(u8, u8, u8, u8), // four numbers that must each be 0 to 255
    V6(String),
}

// MISTAKE (E0255): importing the standard one too makes the name ambiguous.
// use std::net::IpAddr;

// 6.1: Unit, named-field, single-value and tuple variants in one enum.
// WHY not four structs: they would be four types, and `handle` below
// could not accept all of them.
#[derive(Debug, PartialEq)]
pub enum DeskRequest {
    Close,                       // like a unit struct
    Move { aisle: u8, bay: u8 }, // like a struct with named fields
    Note(String),                // like a tuple struct with one field
    SetDueDate(u16, u8, u8),     // like a tuple struct with three fields
}

// 6.1: Enums can have methods, just like structs.
impl DeskRequest {
    // `&self` is the particular variant the method was called on.
    pub fn handle(&self) -> String {
        match self {
            DeskRequest::Close => String::from("Desk closed"),
            DeskRequest::Move { aisle, bay } => format!("Go to aisle {aisle}, bay {bay}"),
            DeskRequest::Note(text) => format!("Note: {text}"),
            DeskRequest::SetDueDate(y, m, d) => format!("Due {y}-{m:02}-{d:02}"),
        }
    }
}
```

### `library_desk/src/absence.rs`
```rust
//! 6.1 The `Option` Enum
//!
//! The standard library defines it like this:
//!     enum Option<T> { None, Some(T) }

// 6.1: Rust has no null. "Maybe no value" is an ordinary enum, `Option<T>`.
// WHY: the return type warns every caller that the title may be unknown.
// `Some` and `None` are in the prelude, so they need no `Option::` prefix.
pub fn shelf_of(title: &str) -> Option<u8> {
    match title {
        "Emma" => Some(3),
        "Dracula" => Some(7),
        _ => None, // `_` is explained in 6.2
    }
}

// 6.1: `<T>` means `Some` can hold any type, and each choice of `T` gives a
// DIFFERENT type. (Generics are covered properly in chapter 10.)
pub fn option_samples() -> (Option<i32>, Option<char>, Option<i32>) {
    let copies = Some(5); // inferred as Option<i32>
    let section = Some('e'); // inferred as Option<char>
    // `None` holds nothing to infer from, so we must write the type.
    let holds: Option<i32> = None;
    (copies, section, holds)
}

// MISTAKE (E0282): the compiler cannot guess `T` from `None` alone.
// pub fn bad_none() { let unknown = None; }

// 6.1: `Option<u8>` and `u8` are different types.
// WHY: you must deal with `None` before using the number.
pub fn floor_of(title: &str) -> u8 {
    let shelf = shelf_of(title);
    // MISTAKE (E0369): you cannot do arithmetic on an `Option<u8>` directly.
    // let floor = shelf / 5;

    // 6.1: `Option` has many methods. `unwrap_or` supplies a fallback.
    shelf.unwrap_or(0) / 5 // unknown titles go to floor 0, the front desk
}

// MISTAKE (E0277): the chapter's own example, adding `T` and `Option<T>`.
// pub fn bad_sum(x: i8, y: Option<i8>) -> i8 { x + y }

// RUNTIME MISTAKE: this compiles, but `.unwrap()` panics on `None`.
// Calling `risky_shelf("Unknown")` would stop the current thread.
pub fn risky_shelf(title: &str) -> u8 {
    shelf_of(title).unwrap() // avoid this when a gap is expected
}
```

### `library_desk/src/matching.rs`
```rust
//! 6.2 The `match` Control Flow Construct

use crate::defining::{Condition, Item, MediaKind}; // `use`: chapter 7

// 6.2: `match` tries arms from top to bottom and runs the first that fits.
// Each arm is `pattern => code`. Unlike `if`, the value need not be a `bool`.
// 6.2: `match` is an expression, so the chosen arm's value is returned.
pub fn loan_days(kind: MediaKind) -> u8 {
    match kind {
        // 6.2: several statements need braces; the last expression is the value.
        // The comma after a braced arm is optional.
        MediaKind::Book => {
            println!("Enjoy your reading!");
            21
        }
        MediaKind::Dvd => 7,
    }
}

// 6.2: Patterns can bind to the data inside a variant.
// WHY: this is how you get the title out of an `Item`.
pub fn describe(item: &Item) -> String {
    match item {
        Item::Book(title) => format!("Book: {title}"),
        Item::Dvd(title) => format!("DVD: {title}"),
    }
}

// 6.2: Bindings work at each level: first the variant, then its struct.
pub fn damage_fee_cents(condition: &Condition) -> u32 {
    match condition {
        Condition::Good => 0,
        Condition::Damaged(report) => {
            // `{report:?}` needs `derive(Debug)` on `DamageReport`.
            println!("Damage found: {report:?}");
            report.pages_torn * 50
        }
    }
}

// 6.2: Matching on `Option<T>`: handle "nothing", or bind the value.
// Clippy would shorten this; the long form is the lesson.
#[allow(clippy::manual_map)]
pub fn renew(renewals_so_far: Option<u8>) -> Option<u8> {
    match renewals_so_far {
        None => None, // no loan, so there is nothing to renew
        Some(count) => Some(count + 1),
    }
}

// 6.2: Matches are EXHAUSTIVE: every possible value needs an arm.
// WHY: forgetting a case becomes a compile error, not a surprise at the desk.
// MISTAKE (E0004): this match has no arm for `None`.
// pub fn bad_renew(x: Option<u8>) -> Option<u8> { match x { Some(n) => Some(n + 1) } }

// 6.2: Catch-all with a name, for when the other value is needed.
// Raffle: ticket 3 wins a bookmark, ticket 7 a tote bag, others get points.
#[derive(Debug, PartialEq)]
pub enum Prize {
    Bookmark,
    ToteBag,
    Points(u8),
}

pub fn raffle(ticket: u8) -> Prize {
    match ticket {
        3 => Prize::Bookmark,
        7 => Prize::ToteBag,
        // Must be LAST, because it matches everything.
        other => Prize::Points(other),
    }
}

// RUNTIME MISTAKE (compiles with an `unreachable_patterns` warning):
// if `other => ...` were the FIRST arm, tickets 3 and 7 would only get points,
// because the later arms could never run.

// 6.2: `_` matches anything but binds nothing.
// WHY: it says "I ignore this value on purpose", with no unused warning.
pub fn can_enter(card_digit: u8) -> &'static str {
    match card_digit {
        0 => "staff",
        _ => "public",
    }
}

// 6.2: `_ => ()` means "do nothing". `()` is the unit value.
// Clippy would shorten this; the long form is the lesson.
#[allow(clippy::single_match)]
pub fn stamp_if_first_visit(visit: u32, stamps: &mut u32) {
    // `&mut` lets us change the caller's number (chapter 4).
    match visit {
        1 => *stamps += 1,
        _ => (),
    }
}

// RUNTIME MISTAKE: `_` on your own enum hides future variants. If `MediaKind`
// gained `Magazine`, this would silently call it "not a DVD" with no error.
// Clippy would shorten this; the long form is the lesson.
#[allow(clippy::match_like_matches_macro)]
pub fn is_dvd(kind: MediaKind) -> bool {
    match kind {
        MediaKind::Dvd => true,
        _ => false,
    }
}
```

### `library_desk/src/concise.rs`
```rust
//! 6.3 Concise Control Flow with `if let` and `let...else`

use crate::defining::Item;

// 6.3: With `match`, caring about one case still needs `_ => ()`.
// Clippy would shorten this; the long form is the lesson.
#[allow(clippy::single_match)]
pub fn announce_with_match(limit: Option<u8>) -> String {
    let mut message = String::new(); // `mut` and `String`: chapters 3 and 8
    match limit {
        Some(max) => message = format!("Limit: {max} loans"),
        _ => (),
    }
    message
}

// 6.3: `if let PATTERN = EXPRESSION` does the same with less noise.
// TRADE-OFF: you lose exhaustive checking. Nothing reminds you about `None`.
pub fn announce_with_if_let(limit: Option<u8>) -> String {
    let mut message = String::new();
    if let Some(max) = limit {
        message = format!("Limit: {max} loans");
    }
    message
}

// MISTAKE (E0425): `max` exists only inside the `if let` block.
// pub fn bad_scope(limit: Option<u8>) -> u8 { if let Some(max) = limit {} max }

// MISTAKE (E0005): a plain `let` cannot use a pattern that might not match.
// pub fn bad_let(limit: Option<u8>) -> u8 { let Some(max) = limit; max }

// 6.3: `else` plays the role of the `_` arm.
pub fn count_non_dvds(item: &Item, count: &mut u32) -> Option<String> {
    if let Item::Dvd(title) = item {
        Some(format!("Unlock the case for {title}"))
    } else {
        *count += 1;
        None
    }
}

// 6.3: Version 1, all the work nested inside `if let`.
// Correct, but the main path is indented and the fallback is far away.
pub fn spine_label_nested(item: &Item) -> Option<String> {
    if let Item::Book(title) = item {
        if title.len() > 10 {
            Some(format!("{title} (long title)"))
        } else {
            Some(format!("{title} (short title)"))
        }
    } else {
        None
    }
}

// 6.3: Version 2, `if let` produces a value or returns early.
// Flatter, but one branch yields a value while the other leaves the function.
pub fn spine_label_early(item: &Item) -> Option<String> {
    let title = if let Item::Book(title) = item {
        title
    } else {
        return None;
    };

    if title.len() > 10 {
        Some(format!("{title} (long title)"))
    } else {
        Some(format!("{title} (short title)"))
    }
}

// 6.3: Version 3, `let...else` keeps the "happy path" unindented.
// `title` is bound in the OUTER scope, for the rest of the function.
pub fn spine_label(item: &Item) -> Option<String> {
    let Item::Book(title) = item else {
        return None; // the `else` block MUST leave this path
    };

    if title.len() > 10 {
        Some(format!("{title} (long title)"))
    } else {
        Some(format!("{title} (short title)"))
    }
}

// MISTAKE (E0308): this `else` block does not return, so execution would
// continue without `title`.
// pub fn bad_else(item: &Item) { let Item::Book(title) = item else { println!("no"); }; }
```

### `library_desk/src/main.rs`
```rust
//! A short tour of the desk. Run with `cargo run`.

use library_desk::absence::{floor_of, option_samples, shelf_of};
use library_desk::concise::{
    announce_with_if_let, announce_with_match, count_non_dvds, spine_label, spine_label_early,
    spine_label_nested,
};
use library_desk::defining::{
    CatalogueCard, Condition, DamageReport, DeskRequest, Event, IpAddr, Item, MediaKind, ShelfMark,
    new_book, shelving_area,
};
use library_desk::matching::{
    can_enter, damage_fee_cents, describe, is_dvd, loan_days, raffle, renew, stamp_if_first_visit,
};

fn main() {
    println!("== 6.1 Defining enums ==");
    let card = CatalogueCard {
        kind: MediaKind::Book,
        title: String::from("Emma"),
    };
    println!("{} goes to the {}", card.title, shelving_area(card.kind));
    println!("DVDs go to the {}", shelving_area(MediaKind::Dvd));

    let book = new_book("Frankenstein");
    let film = Item::Dvd(String::from("Metropolis"));

    let marks = [
        ShelfMark::Dewey(823, 7),
        ShelfMark::Archive(String::from("Box A")),
    ];
    println!("Shelf marks: {marks:?}"); // arrays: chapter 3

    let events = [
        Event::Borrowed(MediaKind::Dvd),
        Event::Returned(Condition::Good),
    ];
    println!("Events: {events:?}");

    let terminals = [IpAddr::V4(127, 0, 0, 1), IpAddr::V6(String::from("::1"))];
    println!("Catalogue terminals: {terminals:?}");

    let requests = [
        DeskRequest::Close,
        DeskRequest::Move { aisle: 2, bay: 5 },
        DeskRequest::Note(String::from("Quiet please")),
        DeskRequest::SetDueDate(2027, 1, 21),
    ];
    for request in &requests {
        // `for` loop: chapter 3
        println!("{}", request.handle());
    }

    println!("== 6.1 Option ==");
    println!("Emma is on shelf {:?}", shelf_of("Emma"));
    println!("Dracula is on floor {}", floor_of("Dracula"));
    println!("Samples: {:?}", option_samples());

    println!("== 6.2 match ==");
    println!("{}", describe(&book));
    println!("Book loan: {} days", loan_days(MediaKind::Book));
    println!("DVD loan: {} days", loan_days(MediaKind::Dvd));
    let torn = Condition::Damaged(DamageReport { pages_torn: 3 });
    println!("Fee: {} cents", damage_fee_cents(&torn));
    println!("Renewals: {:?}, {:?}", renew(Some(1)), renew(None));
    println!("Raffle: {:?} {:?} {:?}", raffle(3), raffle(7), raffle(9));
    println!("Card 0: {}, card 4: {}", can_enter(0), can_enter(4));
    let mut stamps = 0;
    stamp_if_first_visit(1, &mut stamps);
    stamp_if_first_visit(2, &mut stamps);
    println!("Stamps: {stamps}, is DVD: {}", is_dvd(MediaKind::Book));

    println!("== 6.3 if let and let...else ==");
    println!("{}", announce_with_match(Some(3)));
    println!("{}", announce_with_if_let(Some(3)));
    let mut non_dvds = 0;
    for item in [&book, &film] {
        if let Some(note) = count_non_dvds(item, &mut non_dvds) {
            println!("{note}");
        }
    }
    println!("Non-DVDs seen: {non_dvds}");
    for label in [
        spine_label_nested(&book),
        spine_label_early(&book),
        spine_label(&book),
        spine_label(&film),
    ] {
        println!("{label:?}");
    }
}
```

### `library_desk/tests/chapter6.rs`
```rust
//! LATER CHAPTER (11): integration tests, `#[test]` and `assert_eq!`.

use library_desk::absence::*;
use library_desk::concise::*;
use library_desk::defining::*;
use library_desk::matching::*;

#[test]
fn variants_share_one_type() {
    assert_eq!(shelving_area(MediaKind::Book), "stacks");
    assert_eq!(shelving_area(MediaKind::Dvd), "media corner");
}

#[test]
fn variants_carry_data() {
    assert_eq!(new_book("Emma"), Item::Book(String::from("Emma")));
    assert_ne!(
        ShelfMark::Dewey(823, 7),
        ShelfMark::Archive(String::from("823.7"))
    );
}

#[test]
fn our_ip_addr_differs_from_std() {
    let ours = IpAddr::V4(127, 0, 0, 1);
    // A full path reaches the standard type without importing its name.
    let standard: std::net::IpAddr = std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST);
    assert_eq!(ours, IpAddr::V4(127, 0, 0, 1));
    assert!(standard.is_loopback());
}

#[test]
fn methods_handle_every_request() {
    assert_eq!(DeskRequest::Close.handle(), "Desk closed");
    assert_eq!(
        DeskRequest::Move { aisle: 1, bay: 2 }.handle(),
        "Go to aisle 1, bay 2"
    );
    assert_eq!(DeskRequest::Note(String::from("hi")).handle(), "Note: hi");
    assert_eq!(
        DeskRequest::SetDueDate(2027, 1, 5).handle(),
        "Due 2027-01-05"
    );
}

#[test]
fn option_means_maybe() {
    assert_eq!(shelf_of("Emma"), Some(3));
    assert_eq!(shelf_of("Unknown"), None);
    assert_eq!(floor_of("Dracula"), 1);
    assert_eq!(floor_of("Unknown"), 0);
    assert_eq!(option_samples(), (Some(5), Some('e'), None));
}

#[test]
#[should_panic]
fn unwrap_on_none_panics() {
    risky_shelf("Unknown");
}

#[test]
fn match_returns_values_and_binds_data() {
    assert_eq!(loan_days(MediaKind::Book), 21);
    assert_eq!(loan_days(MediaKind::Dvd), 7);
    assert_eq!(describe(&Item::Dvd(String::from("Up"))), "DVD: Up");
    assert_eq!(damage_fee_cents(&Condition::Good), 0);
    let torn = Condition::Damaged(DamageReport { pages_torn: 2 });
    assert_eq!(damage_fee_cents(&torn), 100);
    assert_eq!(renew(Some(0)), Some(1));
    assert_eq!(renew(None), None);
}

#[test]
fn catch_all_patterns() {
    assert_eq!(raffle(3), Prize::Bookmark);
    assert_eq!(raffle(7), Prize::ToteBag);
    assert_eq!(raffle(9), Prize::Points(9));
    assert_eq!(can_enter(0), "staff");
    assert_eq!(can_enter(8), "public");
    let mut stamps = 0;
    stamp_if_first_visit(1, &mut stamps);
    stamp_if_first_visit(2, &mut stamps);
    assert_eq!(stamps, 1);
    assert!(is_dvd(MediaKind::Dvd));
    assert!(!is_dvd(MediaKind::Book));
}

#[test]
fn concise_forms_agree() {
    assert_eq!(announce_with_match(Some(2)), announce_with_if_let(Some(2)));
    assert_eq!(announce_with_match(None), announce_with_if_let(None));

    let book = Item::Book(String::from("Emma"));
    let film = Item::Dvd(String::from("Up"));
    for item in [&book, &film] {
        assert_eq!(spine_label(item), spine_label_nested(item));
        assert_eq!(spine_label(item), spine_label_early(item));
    }

    let mut count = 0;
    assert_eq!(count_non_dvds(&book, &mut count), None);
    assert!(count_non_dvds(&film, &mut count).is_some());
    assert_eq!(count, 1);
}
```

## 4. Commands

```bash
cd library_desk
rustc --version   # 1.85 or newer
cargo build
cargo test        # expect 9 integration tests to pass
cargo run
cargo clippy --all-targets   # optional
```

To try a mistake, uncomment its code line (remove the `//`), run `cargo build`, read the error, then restore the comment. The `IpAddr` import reports other errors along with E0255, because the name clash confuses the code after it.

## 5. Exercises, easy to hard

1. **Easy:** Add `Magazine(String)` to `Item` and run `cargo build`. Fix what the compiler reports, then find the functions that now ignore magazines without any error.
2. **Medium:** Add a method `daily_fine_cents(&self)` to `MediaKind` using an exhaustive `match`, and write a test for both variants.
3. **Harder:** Write `floor_message(title: &str) -> String`. Use `let...else` on `shelf_of` to return early for unknown titles, then use `match` on the floor number with a named catch-all.
4. **Hard:** Model a loan as `LoanState { Available, OnLoan { renewals: u8 }, Reserved(String) }`. Write `borrow` and `renew_loan` methods that return `Option<LoanState>`, with `None` for moves that aren't allowed and a limit of two renewals. Test every combination of method and variant, and avoid `_` arms.

## 6. Summary table

| Concept | File | One-line explanation |
|---|---|---|
| Custom types (C1) | `defining.rs` | Only valid values can be passed in. |
| Variants and `::` (C2, C3) | `defining.rs` | One type with a fixed set of namespaced choices. |
| Enum in a struct (C4) | `defining.rs` | Works, but is wordier than data in variants. |
| Data and constructors (C5, C6) | `defining.rs` | Variants hold values and act as functions. |
| Varied and nested data (C7, C8) | `defining.rs` | Each variant has its own shape. |
| Own `IpAddr` (C9) | `defining.rs`, `chapter6.rs` | No clash unless the standard name is imported. |
| Variant styles (C10) | `defining.rs` | Different shapes remain one type. |
| Methods (C11) | `defining.rs` | `self` is the current variant. |
| `Option<T>` (C12, C13) | `absence.rs` | Absence is explicit and typed. |
| `Option<T>` is not `T` (C14) | `absence.rs` | Handle `None` before using the value. |
| Arms and results (C15–C17) | `matching.rs` | The first matching arm produces the value. |
| Binding (C18, C19) | `matching.rs` | Patterns take data out of variants. |
| Exhaustiveness (C20) | `matching.rs` | A missed case is a compile error. |
| Catch-alls (C21–C23) | `matching.rs` | Use a name, ignore with `_`, or do nothing with `()`. |
| `if let` and `else` (C24–C26) | `concise.rs` | Shorter, but without the exhaustiveness check. |
| Early return (C27) | `concise.rs` | Shows nested and flatter `if let` forms. |
| `let...else` (C28) | `concise.rs` | Bind on success, leave on failure. |
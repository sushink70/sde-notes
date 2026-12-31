I'll read the chapter and its subsections first, then build the project and try to compile and test it.

I read the chapter page and all three subsections (4.1 to 4.3) and built a **restaurant**-themed project. With Rust 1.91.1, it builds, all 10 tests pass, and Clippy reports no warnings. I also uncommented each of the 12 marked mistakes one at a time and confirmed their error codes. The whole project is in `bistro_ownership.zip`, and every source file is printed here too.

- **Edition:** 2024 (minimum Rust 1.85, where an earlier copy differing only in a comment and a lint attribute also passed the tests)
- **Dependencies:** none

## 1. Concept checklist by section

**4.0 Introduction**
- [x] Ownership gives memory safety without a garbage collector

**4.1 What Is Ownership?**
- [x] Garbage collection vs. manual freeing vs. ownership, with no runtime cost
- [x] Stack (last in, first out, fixed size) and heap (allocator, pointer, slower access)
- [x] Function calls push and pop the stack
- [x] The three ownership rules
- [x] Variable scope
- [x] String literal vs. `String`, `String::from`, `::`, `push_str`
- [x] Allocation, automatic `drop`, RAII
- [x] Move: pointer, length and capacity are copied; double free is prevented
- [x] Assigning a new value drops the old one
- [x] `clone`, and no automatic deep copies
- [x] `Copy` types, `Copy` tuples, `Copy` vs. `Drop`
- [x] Passing to functions moves or copies
- [x] Returning values transfers ownership; returning a tuple

**4.2 References and Borrowing**
- [x] `&`, borrowing, references don't drop the value, `*`
- [x] References are immutable by default
- [x] `&mut`, only one at a time
- [x] Data races and their three conditions
- [x] Separate scopes allow successive mutable borrows
- [x] No mixing of readers and a writer
- [x] A borrow ends at its last use
- [x] Dangling references, and returning an owned value instead
- [x] The two rules of references

**4.3 The Slice Type**
- [x] Slices don't own data
- [x] The stale index problem (`first_word` returning `usize`)
- [x] `as_bytes`, `iter().enumerate()`, byte literals
- [x] String slices, range syntax, pointer and length
- [x] UTF-8 boundary panic
- [x] `&str` return values, and compile-time protection
- [x] Literals are slices
- [x] `&str` parameters and deref coercion
- [x] `second_word`
- [x] Other slices (`&[u32]`)

## 2. Folder structure

```text
bistro_ownership/
├── Cargo.toml
├── src/
│   ├── lib.rs
│   ├── main.rs
│   ├── ownership.rs    # 4.1
│   ├── borrowing.rs    # 4.2
│   └── slices.rs       # 4.3
└── tests/
    └── dinner_service.rs
```

I chose a **library with one module per section**, so you can study each part on its own. A small **binary** shows runtime behaviour such as drop order, and **integration tests** check the results. No external crate is needed. Cargo generates `Cargo.lock` itself.

## 3. Files

### `Cargo.toml`
```toml
[package]
name = "bistro_ownership"
version = "0.1.0"
edition = "2024"
rust-version = "1.85"

[dependencies]
```

### `src/lib.rs`
```rust
//! A restaurant-themed tour of chapter 4, "Understanding Ownership".
//!
//! 4.0: ownership lets Rust guarantee memory safety without a garbage
//! collector. WHY it matters: the compiler checks the rules before the
//! program runs, so the checks cost nothing at run time.
//!
//! To try a mistake, remove the `//- ` prefix from one marked block and run
//! `cargo build`. Restore it before trying the next one.
//!
//! Modules are a chapter 7 feature, used only to keep one file per section.

pub mod borrowing; // section 4.2
pub mod ownership; // section 4.1
pub mod slices; // section 4.3
```

### `src/ownership.rs`
```rust
//! Section 4.1: What Is Ownership?
//!
//! 4.1 Memory management: some languages use a garbage collector, others make
//! you free memory by hand. Rust uses ownership rules checked at compile time.
//!
//! 4.1 The three rules:
//!   1. Each value has an owner.
//!   2. There is only one owner at a time.
//!   3. When the owner goes out of scope, the value is dropped.

/// 4.1 Stack: fixed-size values, last in, first out, like a pile of plates.
/// WHY it is fast: the next free spot is always on top, so nothing is searched.
/// The array's size is part of its type, so it can live on the stack.
/// Calling a function pushes its locals; returning pops them.
pub fn count_plates() -> u32 {
    let pile: [u32; 3] = [4, 6, 2];
    pile[0] + pile[1] + pile[2]
}

/// 4.1 Heap: for data whose size is unknown or can change. The allocator finds
/// room (like a host finding a table) and gives back a pointer.
/// WHY it is slower: allocating takes bookkeeping, and reading follows a pointer.
/// 4.1 Ownership exists mainly to manage this heap data.
///
/// 4.1 `String::from` requests heap memory; `::` means "`from` of `String`".
/// `mut` plus `push_str` works because a `String` can grow. A literal cannot:
/// its bytes are fixed inside the compiled program.
pub fn write_order(extra: &str) -> String {
    let mut order = String::from("masala dosa");
    order.push_str(", ");
    order.push_str(extra);

    // MISTAKE E0599: a literal is a `&str`, which has no `push_str`.
    //- let special = "soup";
    //- special.push_str(" of the day");

    order // ownership moves to the caller (see `plate_up` below)
}

/// 4.1 Scope: a variable is valid from its declaration to the closing brace.
pub fn scope_demo() -> usize {
    let length;
    {
        let special = String::from("rasam"); // valid from here
        length = special.len();
    } // `special` is dropped here: its heap memory is returned (rule 3)

    // MISTAKE E0425: `special` does not exist outside its block.
    //- println!("{special}");

    length
}

/// A receipt that announces when it is dropped.
/// LATER CHAPTERS: struct (5), trait and `impl` (10), `Drop` (15). Needed here
/// only to make the invisible `drop` call visible.
// MISTAKE E0184: a type with `Drop` cannot also be `Copy`. WHY: copies would
// each run the clean-up for what is meant to be one value.
//- #[derive(Clone, Copy)]
pub struct Ticket(pub u32);

impl Drop for Ticket {
    fn drop(&mut self) {
        println!("    drop: ticket #{}", self.0);
    }
}

/// 4.1 `drop` runs automatically. This pattern is called RAII.
/// 4.1 Scope and assignment: assigning a new value drops the old one at once,
/// WHY: nothing can reach the old value any more.
/// Run `cargo run` to see the order: #1, "still open", #3, #2.
pub fn drop_order() {
    let mut _current = Ticket(1);
    _current = Ticket(2); // #1 is dropped on this line
    println!("    still open");
    {
        let _short_lived = Ticket(3);
    } // #3 is dropped here
} // #2 is dropped here

/// 4.1 Move: a `String` is (pointer, length, capacity) on the stack plus text
/// on the heap. `let b = a;` copies those three fields, not the text, and then
/// invalidates `a`.
/// WHY: if both stayed valid, both would free the same memory (a double free).
// Two bindings on purpose, to show two moves in a row.
#[allow(clippy::let_and_return)]
pub fn hand_over_order(order: String) -> String {
    let waiter = order;
    let chef = waiter; // `waiter` is no longer valid

    // MISTAKE E0382: borrow of a moved value.
    //- println!("{waiter}");

    chef
}

/// 4.1 Clone: an explicit deep copy of the heap data.
/// WHY explicit: it can be expensive, and Rust never deep-copies by itself.
pub fn duplicate_order(order: &str) -> (String, String) {
    let original = String::from(order);
    let copy = original.clone();
    (original, copy) // both are valid
}

/// 4.1 Stack-only data is `Copy`: integers, `bool`, floats, `char`, and tuples
/// made only of `Copy` types.
/// WHY no move: copying is cheap and there is no heap memory to free twice.
pub fn copy_table_info() -> (u32, bool, f64, char, (u32, char)) {
    let table = 7_u32;
    let occupied = true;
    let bill = 420.5_f64;
    let section = 'B';
    let seat = (table, section);

    let table2 = table;
    let occupied2 = occupied;
    let bill2 = bill;
    let section2 = section;
    let seat2 = seat;

    // Every original is still usable after the assignment.
    assert!(table == table2 && occupied == occupied2 && bill == bill2);
    assert!(section == section2 && seat == seat2);

    // MISTAKE E0382: a tuple containing a `String` is not `Copy`.
    //- let pair = (1, String::from("idli"));
    //- let moved = pair;
    //- println!("{} {}", pair.1, moved.1);

    (table, occupied, bill, section, seat)
}

/// 4.1 Ownership and functions: passing a `String` moves it, exactly like
/// assignment. It is dropped when this function ends.
pub fn serve(dish: String) -> usize {
    dish.len()
}

/// 4.1 Passing a `u32` copies it, so the caller keeps its own.
pub fn call_table(number: u32) -> u32 {
    number
}

/// 4.1 Return values transfer ownership to the caller.
pub fn plate_up() -> String {
    String::from("vada")
}

/// 4.1 Takes ownership and gives it back.
pub fn garnish(mut dish: String) -> String {
    dish.push_str(" with coriander");
    dish
}

/// 4.1 Returning a tuple hands the `String` back along with a result.
/// WHY this is clumsy: references (4.2) remove the need for it.
pub fn measure_and_return(dish: String) -> (String, usize) {
    let length = dish.len();
    (dish, length)
}

/// Shows moves and copies at a call site.
pub fn service_round() -> (u32, usize) {
    let dish = String::from("upma");
    let table = 5;

    let length = serve(dish); // `dish` moves in
    let called = call_table(table); // `table` is copied

    // MISTAKE E0382: `dish` was moved into `serve`.
    //- println!("{dish}");

    (table + called, length) // `table` is still valid
}
```

### `src/borrowing.rs`
```rust
//! Section 4.2: References and Borrowing
//!
//! 4.2 The rules:
//!   1. Either ONE mutable reference OR any number of immutable references.
//!   2. References must always be valid.

/// 4.2 `&` borrows: read a value without owning it, like reading a menu that
/// stays the restaurant's. WHY nothing is dropped here: we are not the owner.
///
/// `&String` mirrors the book. Section 4.3 explains why `&str` is better, so
/// the lint that says so is silenced.
#[allow(clippy::ptr_arg)]
pub fn menu_length(menu: &String) -> usize {
    // MISTAKE E0596: references are immutable by default.
    //- menu.push_str(", payasam");
    menu.len()
}

/// 4.2 `&mut` borrows with permission to change the value.
/// WHY it is in the signature: callers can see that the order may change.
pub fn add_item(order: &mut String, item: &str) {
    order.push_str(", ");
    order.push_str(item);
}

/// 4.2 `*` dereferences: follow the reference to the number itself.
/// LATER CHAPTERS: the book covers `*` properly in chapters 8 and 15.
pub fn seat_one_more(guests: &mut u32) {
    *guests += 1;
}

/// 4.2 Only one mutable borrow at a time.
/// WHY: it prevents data races, which need all three of: two or more pointers
/// to the same data, at least one writing, and no synchronisation.
pub fn two_waiters_take_turns() -> String {
    let mut pad = String::from("table 4");

    {
        let first = &mut pad;
        add_item(first, "poha");
    } // `first` ends here

    let second = &mut pad;
    add_item(second, "chai");

    // MISTAKE E0499: two mutable borrows alive at once.
    //- let a = &mut pad;
    //- let b = &mut pad;
    //- println!("{a} {b}");

    pad
}

/// 4.2 Many readers are fine, and a reference's scope ends at its LAST USE,
/// not at the closing brace. WHY: once readers are done, a writer is safe.
pub fn read_then_edit() -> (usize, String) {
    let mut board = String::from("specials");

    let guest1 = &board;
    let guest2 = &board;
    let seen = guest1.len() + guest2.len(); // last use of both

    let chef = &mut board; // allowed
    chef.push_str(": biryani");

    // MISTAKE E0502: writing while a reader is still in use.
    //- let reader = &board;
    //- let writer = &mut board;
    //- println!("{reader} {writer}");

    // MISTAKE E0505: moving a value while it is borrowed. (E0382 follows,
    // because `board` is also used after the move.)
    //- let reader = &board;
    //- let gone = board;
    //- println!("{reader} {gone}");

    (seen, board)
}

// 4.2 Dangling references: the compiler refuses to return a reference to a
// local. WHY: the local is dropped at the end of the function.
// MISTAKE E0106: missing lifetime specifier (lifetimes are chapter 10).
//- pub fn dangle() -> &String {
//-     let soup = String::from("rasam");
//-     &soup
//- }

/// 4.2 The fix: return the owned value, which moves it out.
pub fn no_dangle() -> String {
    String::from("rasam")
}
```

### `src/slices.rs`
```rust
//! Section 4.3: The Slice Type
//!
//! A slice is a reference to a contiguous run of elements. It owns nothing.

/// 4.3 The problem: an index is not connected to the string it came from.
/// If the order is cleared, the number silently becomes meaningless. That is a
/// logic bug with NO compile error (see `stale_index_demo`).
///
/// `as_bytes` views the text as bytes; `b' '` is a byte literal.
/// LATER CHAPTERS: `iter().enumerate()` (13), the `&byte` pattern (6).
#[allow(clippy::ptr_arg)]
pub fn first_word_end(order: &String) -> usize {
    let bytes = order.as_bytes();
    for (i, &byte) in bytes.iter().enumerate() {
        if byte == b' ' {
            return i;
        }
    }
    order.len()
}

/// 4.3 Returns (the saved index, the length after clearing).
pub fn stale_index_demo() -> (usize, usize) {
    let mut order = String::from("paneer tikka");
    let end = first_word_end(&order);
    order.clear();
    (end, order.len()) // (6, 0): `&order[..end]` would now panic
}

/// 4.3 The fix: return a `&str`, a pointer plus a length, tied to the text.
/// WHY `&str` as the parameter: it accepts literals, slices and `&String`
/// (the last through deref coercion, chapter 15).
/// ASCII is assumed for word splitting, as in the book.
// The explicit `[..]` is kept on purpose to show the syntax.
#[allow(clippy::redundant_slicing)]
pub fn first_word(order: &str) -> &str {
    let bytes = order.as_bytes();
    for (i, &byte) in bytes.iter().enumerate() {
        if byte == b' ' {
            return &order[..i];
        }
    }
    &order[..]
}

/// 4.3 Slicing a slice. Returns "" when there is no second word.
/// Expects single spaces between words.
pub fn second_word(order: &str) -> &str {
    let end = first_word(order).len();
    if end == order.len() {
        return "";
    }
    first_word(&order[end + 1..])
}

/// 4.3 Range syntax: `[start..end]` includes `start` and excludes `end`.
/// The start, the end, or both can be left out.
#[allow(clippy::redundant_slicing)]
pub fn range_forms(order: &str) -> (&str, &str, &str) {
    let middle = order.len() / 2;
    (&order[..middle], &order[middle..], &order[..])
}

/// 4.3 String literals are `&str` slices pointing into the program itself,
/// which is WHY they are immutable.
/// LATER CHAPTERS: `'static` (10) says the text lives for the whole run.
pub fn house_motto() -> &'static str {
    "Eat well"
}

/// 4.3 Range ends are BYTE positions and must fall between characters.
/// RUNTIME MISTAKE, no compile error: `è` takes two bytes, so this panics
/// for "Crème" with `end == 3`. An `end` past the length panics too.
pub fn cut_label(label: &str, end: usize) -> &str {
    &label[..end]
}

/// 4.3 Other slices: `&[u32]` is a pointer plus a length into an array.
/// WHY a slice parameter: it works for any number of prices.
pub fn total(prices: &[u32]) -> u32 {
    let mut sum = 0;
    for price in prices {
        sum += price;
    }
    sum
}

/// 4.3 The compiler now catches the stale-data bug.
pub fn slice_protects_order() -> String {
    let mut order = String::from("lemon rice");
    let word = first_word(&order);
    let saved = String::from(word); // own a copy before changing `order`
    order.clear();

    // MISTAKE E0502: `clear` needs `&mut` while `word` is still in use.
    //- let word = first_word(&order);
    //- order.clear();
    //- println!("{word}");

    saved
}
```

### `src/main.rs`
```rust
//! A short dinner service that runs the examples.
use bistro_ownership::{borrowing, ownership, slices};

fn main() {
    println!("== 4.1 Ownership ==");
    println!("plates on the stack: {}", ownership::count_plates());
    println!("order: {}", ownership::write_order("filter coffee"));
    println!("special name length: {}", ownership::scope_demo());

    println!("drop order:");
    ownership::drop_order();

    let order = String::from("two idlis");
    let order = ownership::hand_over_order(order); // move in, move back
    let (first, second) = ownership::duplicate_order(&order);
    println!("original: {first}, clone: {second}");
    println!("copied: {:?}", ownership::copy_table_info());
    println!("service round: {:?}", ownership::service_round());

    let dish = ownership::garnish(ownership::plate_up());
    let (dish, length) = ownership::measure_and_return(dish);
    println!("{dish} ({length} bytes)");

    println!("\n== 4.2 Borrowing ==");
    let mut menu = String::from("thali");
    println!("menu length: {}", borrowing::menu_length(&menu));
    borrowing::add_item(&mut menu, "lassi");
    println!("menu: {menu}");
    let mut guests = 3;
    borrowing::seat_one_more(&mut guests);
    println!("guests: {guests}");
    println!("{}", borrowing::two_waiters_take_turns());
    println!("{:?}", borrowing::read_then_edit());
    println!("soup: {}", borrowing::no_dangle());

    println!("\n== 4.3 Slices ==");
    println!("index vs. length: {:?}", slices::stale_index_demo());
    println!("first word: {}", slices::first_word("ghee roast"));
    println!("second word: {}", slices::second_word("curd rice"));
    println!("ranges: {:?}", slices::range_forms("samosa"));
    println!("motto: {}", slices::house_motto());
    println!("label: {}", slices::cut_label("Crème", 2));
    let prices: [u32; 4] = [80, 120, 40, 60];
    println!("middle two cost: {}", slices::total(&prices[1..3]));
    println!("saved word: {}", slices::slice_protects_order());
}
```

### `tests/dinner_service.rs`
```rust
//! Integration tests (chapter 11). They use only the library's public items.
use bistro_ownership::{borrowing, ownership, slices};

#[test]
fn move_keeps_the_same_heap_buffer() {
    // 4.1: a move copies pointer, length and capacity, not the text.
    let order = String::from("dosa");
    let address = order.as_ptr();
    let moved = ownership::hand_over_order(order);
    assert_eq!(moved.as_ptr(), address);
}

#[test]
fn clone_makes_a_second_buffer() {
    let (a, b) = ownership::duplicate_order("dosa");
    assert_eq!(a, b);
    assert_ne!(a.as_ptr(), b.as_ptr());
}

#[test]
fn ownership_basics() {
    assert_eq!(ownership::count_plates(), 12);
    assert_eq!(ownership::write_order("chai"), "masala dosa, chai");
    assert_eq!(ownership::scope_demo(), 5);
    assert_eq!(
        ownership::copy_table_info(),
        (7, true, 420.5, 'B', (7, 'B'))
    );
    assert_eq!(ownership::service_round(), (10, 4));
    let dish = ownership::garnish(ownership::plate_up());
    let (dish, length) = ownership::measure_and_return(dish);
    assert_eq!(dish, "vada with coriander");
    assert_eq!(length, dish.len());
}

#[test]
fn borrowing_rules() {
    let mut order = String::from("thali");
    assert_eq!(borrowing::menu_length(&order), 5);
    borrowing::add_item(&mut order, "lassi");
    assert_eq!(order, "thali, lassi");

    let mut guests = 1;
    borrowing::seat_one_more(&mut guests);
    assert_eq!(guests, 2);

    assert_eq!(borrowing::two_waiters_take_turns(), "table 4, poha, chai");
    assert_eq!(
        borrowing::read_then_edit(),
        (16, String::from("specials: biryani"))
    );
    assert_eq!(borrowing::no_dangle(), "rasam");
}

#[test]
fn words_and_ranges() {
    let order = String::from("curd rice please");
    assert_eq!(slices::first_word(&order), "curd"); // &String
    assert_eq!(slices::first_word(&order[5..]), "rice"); // slice
    assert_eq!(slices::first_word("idli"), "idli"); // literal
    assert_eq!(slices::first_word(""), "");
    assert_eq!(slices::second_word(&order), "rice");
    assert_eq!(slices::second_word("idli"), "");
    assert_eq!(slices::range_forms("samosa"), ("sam", "osa", "samosa"));
    assert_eq!(slices::house_motto(), "Eat well");
}

#[test]
fn a_slice_points_into_the_original() {
    let order = String::from("curd rice");
    let rice = &order[5..9];
    assert_eq!(rice.len(), 4);
    assert_eq!(rice.as_ptr(), order.as_bytes()[5..].as_ptr());
}

#[test]
fn stale_index_and_the_fix() {
    assert_eq!(slices::stale_index_demo(), (6, 0));
    assert_eq!(slices::slice_protects_order(), "lemon");
}

#[test]
fn array_slices() {
    let prices = [80, 120, 40, 60];
    assert_eq!(&prices[1..3], &[120, 40]);
    assert_eq!(slices::total(&prices[1..3]), 160);
    assert_eq!(slices::total(&prices), 300);
}

#[test]
#[should_panic]
fn slicing_inside_a_character_panics() {
    slices::cut_label("Crème", 3);
}

#[test]
#[should_panic]
fn slicing_past_the_end_panics() {
    slices::cut_label("tea", 10);
}
```

## 4. Commands

```bash
unzip bistro_ownership.zip
cd bistro_ownership
cargo build
cargo run
cargo test
cargo clippy --all-targets -- -D warnings   # optional lint check
```

## 5. Exercises

1. **Easy:** In `main`, create a `String`, pass it to `ownership::serve`, then try to print it. Fix the error twice: once with `clone`, and once by changing `serve` to borrow. Which is better, and why?
2. **Medium:** Write `add_service_charge(bill: &mut u32)` that adds 10%. Test it, then try holding two `&mut` borrows of the same bill and using both.
3. **Harder:** Write `last_word(order: &str) -> &str` using only loops and slices. Test an empty string, one word and a trailing space, and decide what each should return.
4. **Hard:** Write `best_run(prices: &[u32], n: usize) -> &[u32]` returning the `n` neighbouring prices with the largest total, or an empty slice if `n` is too large. Then change one price while still holding the result. Predict the error code before compiling.

## 6. Summary table

| Concept | File | One-line explanation |
|---|---|---|
| Safety without GC (4.0) | `lib.rs` | Rules are checked at compile time. |
| Memory management approaches | `ownership.rs` | GC, manual freeing, or ownership. |
| Stack and function calls | `ownership.rs` | Fixed-size data, pushed and popped in order. |
| Heap | `ownership.rs` | Allocated at run time and reached by pointer. |
| Three ownership rules | `ownership.rs` | One owner; the value is dropped when it leaves scope. |
| Scope | `ownership.rs` | A name is valid until its block ends. |
| Literal vs. `String` | `ownership.rs` | Only `String` can grow. |
| `drop` and RAII | `ownership.rs` | Clean-up happens automatically. |
| Reassignment | `ownership.rs` | The old value is dropped at once. |
| Move | `ownership.rs`, tests | Ownership transfers without copying heap text. |
| `clone` | `ownership.rs`, tests | An explicit deep copy. |
| `Copy` and `Drop` | `ownership.rs` | Simple values are copied; a type can't have both traits. |
| Functions and returns | `ownership.rs` | Arguments and results move or copy. |
| Returning tuples | `ownership.rs` | Hands ownership back, clumsily. |
| `&` and borrowing | `borrowing.rs` | Use a value without owning it. |
| `&mut` and `*` | `borrowing.rs` | Change a borrowed value. |
| One writer or many readers | `borrowing.rs` | Prevents conflicting access and data races. |
| Borrow ends at last use | `borrowing.rs` | A writer may follow finished readers. |
| Dangling references | `borrowing.rs` | A reference can't outlive its data. |
| Stale index | `slices.rs` | A bare number isn't tied to the text. |
| Byte scanning | `slices.rs` | `as_bytes` and a loop find spaces. |
| String slices and ranges | `slices.rs` | A pointer and length into text. |
| Literals and `&str` parameters | `slices.rs` | One function accepts many string forms. |
| `second_word` | `slices.rs` | Slices can be sliced again. |
| UTF-8 boundaries | `slices.rs`, tests | A bad range panics at run time. |
| Slice protection | `slices.rs` | The compiler blocks changes while a slice is in use. |
| Array slices | `slices.rs`, `main.rs`, tests | `&[u32]` borrows part of an array. |
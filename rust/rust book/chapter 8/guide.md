I built a library-themed project around vectors (shelves), strings (labels and signs) and hash maps (lending records). On Rust 1.97.1 it builds, passes all 8 tests and passes Clippy with warnings denied. I also uncommented each of the 15 compile-error examples one at a time, and each produced its stated error code. Everything is also in `library_collections.zip`.

I read the chapter index and sections 8.1 to 8.3. **Edition:** 2024 (needs Rust 1.85 or newer, though I only tested 1.97.1). **Dependencies:** none.

**Structure:** a library crate with one module per section, so the code maps onto the chapter. A small binary gives a visible tour, and integration tests check the behaviour, including the two panics.

## 1. Concept checklist by section

The book numbers only 8.1 to 8.3, so the third digit is mine.

**8.0 Introduction**
- Collections are heap-allocated and growable, unlike arrays and tuples. The standard library has others besides these three.

**8.1 Vectors**
1. `Vec::new` and type annotation
2. `vec!` and type inference
3. `push` and mutability
4. Indexing, and its panic
5. `get` returning `Option`
6. Borrowing rules and reallocation
7. Enums for mixed types, with `match`
8. Immutable iteration
9. Mutable iteration and `*`
10. `pop`
11. Dropping a vector drops its elements

**8.2 Strings**
1. `str` and `String`
2. `new`, `to_string`, `String::from`
3. UTF-8 text in many languages
4. `push_str`
5. `push`
6. `+`, moves and deref coercion
7. `format!`
8. No integer indexing
9. Internal bytes and `len`
10. Bytes, scalar values, grapheme clusters
11. Range slicing and its panic
12. Iterating with `chars` and `bytes`
13. Methods such as `contains` and `replace`

**8.3 Hash maps**
1. `use std::collections::HashMap`
2. `new`, `insert`, same-type keys and values
3. `get`, `copied`, `unwrap_or`
4. Arbitrary iteration order
5. Ownership: copied or moved
6. Storing references
7. Overwriting
8. `entry().or_insert()`
9. Updating from the old value
10. Hashing functions and hashers

**Later-chapter items, labelled in the code:** generics, traits and lifetimes (Ch. 10), tests (Ch. 11), deref coercion (Ch. 15) and trait objects (Ch. 18, mentioned only).

## 2. Folder structure

```text
library_collections/
├── Cargo.toml
├── src/
│   ├── lib.rs
│   ├── vectors.rs
│   ├── strings.rs
│   ├── hash_maps.rs
│   └── main.rs
└── tests/
    └── library_tour.rs
```

## 3. Files

Lines starting `//~` are the broken code. To try one, delete the `//~ ` from that block and run `cargo check`.

### `library_collections/Cargo.toml`

```toml
[package]
name = "library_collections"
version = "0.1.0"
edition = "2024"
rust-version = "1.85"

[dependencies]
# None: all of Chapter 8 is covered by the standard library.
```

### `library_collections/src/lib.rs`

```rust
//! A small town library that teaches Chapter 8, "Common Collections".
//!
//! [8.0] Collections hold many values on the heap, so their size can change
//! while the program runs. An array or tuple has a length fixed at compile
//! time, which is no use for a library that keeps buying books.
//! The three common ones are vectors, strings and hash maps. Others (such as
//! `VecDeque` and `BTreeMap`) are documented in `std::collections`.
//!
//! "8.1.3" means section 8.1, third topic. The book numbers only 8.1 to 8.3;
//! the third digit is this project's own.

pub mod hash_maps;
pub mod strings;
pub mod vectors;
```

### `library_collections/src/vectors.rs`

```rust
//! [8.1] Vectors: the library's shelves.

/// [8.1.7] A vector holds ONE type. An enum lets one catalogue row mix kinds
/// of data, because every variant has the same type: `CatalogueCell`.
#[derive(Debug, PartialEq)]
pub enum CatalogueCell {
    Pages(i32),
    Price(f64),
    Title(String),
}

/// [8.1.1] `Vec::new` makes an empty vector. WHY the annotation: with no
/// values yet, Rust cannot infer the element type. (`Vec<T>` is generic; you
/// write your own generics in Chapter 10.)
pub fn empty_shelf() -> Vec<String> {
    let shelf: Vec<String> = Vec::new();
    // MISTAKE E0282: nothing tells Rust what the vector holds.
    //~ let unknown = Vec::new();
    shelf
}

/// [8.1.2] `vec!` creates a filled vector. WHY no annotation: the values give
/// the type away, and plain integers default to `i32`.
pub fn starting_page_counts() -> Vec<i32> {
    let pages = vec![100, 320, 57];
    // MISTAKE E0308: all elements must have the same type.
    //~ let mixed = vec![1, "two"];
    pages
}

/// [8.1.3] `push` appends. WHY `&mut`: growing a vector changes it.
/// Taking a reference leaves ownership with the caller.
pub fn acquire(shelf: &mut Vec<String>, title: &str) {
    // MISTAKE E0596: cannot push through an immutable binding.
    //~ let frozen: Vec<i32> = Vec::new();
    //~ frozen.push(1);
    shelf.push(String::from(title));
}

/// [8.1.4] Indexing returns the element and PANICS if the index is out of
/// bounds. Use it when a bad index means the program itself is wrong.
pub fn title_at(shelf: &[String], index: usize) -> &String {
    // `&[String]` is a slice (Chapter 4). `&Vec<String>` coerces to it.
    &shelf[index]
}

/// [8.1.5] `get` returns `Option<&T>`. WHY: a number typed by a visitor may
/// well be too large, and that should not crash the front desk.
pub fn describe_slot(shelf: &[String], index: usize) -> String {
    match shelf.get(index) {
        Some(title) => format!("Slot {index}: {title}"),
        None => format!("No slot {index}; the shelf has {} books", shelf.len()),
    }
}

/// [8.1.6] A reference into a vector blocks changes to the whole vector.
/// WHY: `push` may move every element to a bigger block of memory, which
/// would leave the old reference pointing at freed memory.
pub fn first_then_add(shelf: &mut Vec<i32>, new_pages: i32) -> Option<i32> {
    // MISTAKE E0502: `first` is still in use after the push.
    //~ let first = &shelf[0];
    //~ shelf.push(new_pages);
    //~ println!("{first}");

    // Fix: copy the number out, so no borrow remains.
    let first = shelf.first().copied(); // same as `get(0)`
    shelf.push(new_pages);
    first
}

/// [8.1.8] `for x in &v` borrows each element, so the vector stays usable.
pub fn total_pages(pages: &Vec<i32>) -> i32 {
    let mut total = 0;
    for count in pages {
        // `pages` is already `&Vec<i32>`
        total += count;
    }
    total
}

/// [8.1.9] `&mut` iteration changes elements in place. WHY `*`: `count` is a
/// reference, and we want to change the number it points to.
pub fn add_appendix(pages: &mut Vec<i32>, extra: i32) {
    for count in &mut *pages {
        *count += extra;
    }
    // MISTAKE E0502: the loop borrows the vector, so it cannot grow mid-loop.
    //~ for count in &*pages {
    //~     pages.push(*count);
    //~ }
}

/// [8.1.7] WHY an enum plus `match`: the compiler checks that every kind of
/// cell is handled. If the set of types is unknown until runtime, you need
/// trait objects instead (Chapter 18, not used here).
pub fn describe_cell(cell: &CatalogueCell) -> String {
    // MISTAKE E0004: leaving out a variant is not allowed.
    //~ match cell { CatalogueCell::Pages(_) => {} }
    match cell {
        CatalogueCell::Pages(n) => format!("{n} pages"),
        CatalogueCell::Price(p) => format!("price {p:.2}"),
        CatalogueCell::Title(t) => format!("title {t}"),
    }
}

/// [8.1.7] One vector, three kinds of data.
pub fn sample_row() -> Vec<CatalogueCell> {
    vec![
        CatalogueCell::Title(String::from("Emma")),
        CatalogueCell::Pages(474),
        CatalogueCell::Price(10.12),
    ]
}

/// [8.1.10] `pop` removes the last element and returns `Option<T>`, because
/// the vector may be empty. The caller now owns the value.
pub fn lend_last(shelf: &mut Vec<String>) -> Option<String> {
    shelf.pop()
}

/// [8.1.11] Dropping a vector drops its elements, so no manual freeing.
#[allow(clippy::useless_vec)] // a vector on purpose, to show it being dropped
pub fn temporary_display() -> usize {
    let count;
    {
        let display = vec![String::from("Dune"), String::from("Emma")];
        count = display.len();
    } // `display` and both Strings are freed here.

    // MISTAKE E0597: a reference cannot outlive the vector it points into.
    //~ let kept;
    //~ {
    //~     let display = vec![1, 2];
    //~     kept = &display[0];
    //~ }
    //~ println!("{kept}");
    count
}
```

### `library_collections/src/strings.rs`

```rust
//! [8.2] Strings: labels, signs and titles.

/// [8.2.1] `str` (usually seen as `&str`) is borrowed text; a literal lives in
/// the program binary. `String` is owned, growable UTF-8 from the standard
/// library. [8.2.2] There are three common ways to create one.
pub fn new_labels() -> (String, String, String) {
    let mut blank = String::new(); // empty, to be filled later
    blank.push_str("New arrivals");
    let from_display = "Fiction".to_string(); // any `Display` type has this
    let from_literal = String::from("History"); // same result for a literal
    (blank, from_display, from_literal)
}

/// [8.2.3] Any valid UTF-8 can be stored, so signs work in many languages.
pub fn welcome_signs() -> Vec<String> {
    vec![
        String::from("Welcome"),
        String::from("ಸುಸ್ವಾಗತ"),
        String::from("नमस्ते"),
        String::from("Здравствуйте"),
        String::from("こんにちは"),
        String::from("السلام عليكم"),
    ]
}

/// [8.2.4] `push_str` takes `&str`. WHY: appending only needs to read the
/// suffix, so the caller keeps it. [8.2.5] `push` adds exactly one `char`.
pub fn shelf_code(section: &str) -> String {
    let mut code = String::from(section);
    let suffix = "-A";
    code.push_str(suffix);
    code.push('1');
    // `suffix` is still usable here because it was only borrowed.
    debug_assert_eq!(suffix, "-A");
    // MISTAKE E0308: double quotes make a `&str`, not a `char`.
    //~ code.push("2");
    code
}

/// [8.2.6] `+` calls `add(self, s: &str) -> String`. WHY the left side moves:
/// its buffer is reused for the result. `&author` is `&String`, which deref
/// coercion turns into `&str` (Chapter 15 explains it).
#[allow(clippy::ptr_arg)] // `&String` on purpose, to show the coercion
pub fn join_with_plus(title: String, author: &String) -> String {
    let label = title + " by " + author;
    // MISTAKE E0382: `title` was moved into `+`.
    //~ println!("{title}");
    // MISTAKE E0308: the right side must be `&str`, not `String`.
    //~ let twice = String::from("a") + String::from("b");
    label
}

/// [8.2.7] `format!` returns a new `String` and only borrows its arguments.
/// WHY prefer it: it is easier to read than a chain of `+`.
pub fn catalogue_label(section: &String, shelf: &String, title: &String) -> String {
    format!("{section}-{shelf}-{title}")
}

/// [8.2.9] A `String` wraps a `Vec<u8>`, so `len` counts BYTES, not letters.
/// "Hola" is 4 bytes; "Здравствуйте" is 12 letters but 24 bytes.
pub fn byte_length(text: &str) -> usize {
    // [8.2.8] MISTAKE E0277: strings cannot be indexed by an integer.
    // WHY: byte 0 may be only part of a character, and finding the n-th
    // character means scanning, so it cannot promise constant time.
    //~ let letter = text[0];
    text.len()
}

/// [8.2.10] Three views of text: bytes, `char`s (Unicode scalar values) and
/// grapheme clusters (what a reader calls letters). Returns the first two.
/// The standard library has no grapheme splitting; that needs a crate.
pub fn bytes_and_chars(text: &str) -> (usize, usize) {
    let mut bytes = 0;
    for _byte in text.bytes() {
        bytes += 1;
    }
    let mut chars = 0;
    for _ch in text.chars() {
        chars += 1;
    }
    (bytes, chars)
}

/// [8.2.10] Hand-written grapheme clusters for "नमस्ते", as the book lists
/// them. Segmentation rules vary by Unicode version, so a crate may differ.
pub const NAMASTE_CLUSTERS: [&str; 4] = ["न", "म", "स्", "ते"];

/// [8.2.11] A range slices by BYTE positions, and both ends must fall on
/// character boundaries or the program PANICS.
pub fn spine_label(title: &str, end_byte: usize) -> &str {
    // RUNTIME MISTAKE: `&"Здравствуйте"[0..1]` compiles for a `&str` value,
    // then panics because byte 1 is inside 'З'. See the integration tests.
    &title[0..end_byte]
}

/// [8.2.12] To take the first `n` characters safely, walk `chars()`.
/// WHY: this can never cut a character in half (it can split a grapheme).
#[allow(clippy::explicit_counter_loop)] // `enumerate` is Chapter 13
pub fn first_chars(title: &str, n: usize) -> String {
    let mut out = String::new();
    let mut taken = 0;
    for ch in title.chars() {
        if taken == n {
            break;
        }
        out.push(ch);
        taken += 1;
    }
    out
}

/// [8.2.13] `contains` searches and `replace` builds a new `String`. WHY use
/// them: they handle UTF-8 boundaries for you.
pub fn retitle(title: &str, old: &str, new: &str) -> Option<String> {
    if title.contains(old) {
        Some(title.replace(old, new))
    } else {
        None
    }
}
```

### `library_collections/src/hash_maps.rs`

```rust
//! [8.3] Hash maps: the lending desk's records.

// [8.3.1] WHY `use`: `HashMap` is not in the prelude, and it has no
// built-in macro like `vec!`.
use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::BuildHasherDefault;

/// [8.3.2] `new` plus `insert`. All keys share one type, and so do all
/// values. The entries are stored on the heap.
pub fn opening_stock() -> HashMap<String, i32> {
    let mut stock = HashMap::new();
    stock.insert(String::from("Dune"), 3);
    // Different keys may share a value.
    stock.insert(String::from("Emma"), 3);
    // MISTAKE E0308: this map's values are integers.
    //~ stock.insert(String::from("Ulysses"), "one");
    stock
}

/// [8.3.3] `get` returns `Option<&V>` since the key may be missing.
/// `copied` gives `Option<i32>`, and `unwrap_or(0)` supplies a default.
pub fn copies_of(stock: &HashMap<String, i32>, title: &str) -> i32 {
    stock.get(title).copied().unwrap_or(0)
}

/// [8.3.4] Iteration order is ARBITRARY. WHY sort here: output and tests
/// need a predictable order.
pub fn stock_report(stock: &HashMap<String, i32>) -> Vec<String> {
    let mut lines = Vec::new();
    for (title, copies) in stock {
        lines.push(format!("{title}: {copies}"));
    }
    lines.sort();
    lines
}

/// [8.3.5] Owned keys and values MOVE into the map, which becomes their
/// owner. `Copy` values such as `i32` are copied instead.
pub fn register_loan(loans: &mut HashMap<String, i32>, member: String, days: i32) -> i32 {
    loans.insert(member, days);
    // MISTAKE E0382: `member` now belongs to the map.
    //~ println!("{member}");
    days // still usable: it was copied
}

/// [8.3.6] A map can hold references, which moves nothing. The borrowed text
/// must live as long as the map. (The `'a` is a lifetime, Chapter 10; it is
/// needed to return a map of borrowed strings.)
pub fn borrowed_index<'a>(title: &'a str, author: &'a str) -> HashMap<&'a str, &'a str> {
    let mut index = HashMap::new();
    index.insert(title, author);
    // MISTAKE E0597: the map would outlive the borrowed String.
    //~ let mut dangling: HashMap<&str, i32> = HashMap::new();
    //~ {
    //~     let temp = String::from("Temp");
    //~     dangling.insert(&temp, 1);
    //~ }
    //~ println!("{}", dangling.len());
    index
}

/// [8.3.7] OVERWRITE: a key has one value, so a second `insert` replaces it.
pub fn set_copies(stock: &mut HashMap<String, i32>, title: &str, copies: i32) {
    // RUNTIME MISTAKE: using `insert` to ADD copies silently discards the old
    // count. No error or warning. Use `add_copies` below.
    stock.insert(String::from(title), copies);
}

/// [8.3.8] INSERT IF ABSENT: `entry(..).or_insert(..)` leaves an existing
/// value alone, with no separate lookup.
pub fn ensure_listed(stock: &mut HashMap<String, i32>, title: &str) {
    stock.entry(String::from(title)).or_insert(1);
}

/// [8.3.9] UPDATE FROM THE OLD VALUE: `or_insert` returns `&mut V`, so `*`
/// is needed to change the number inside the map.
pub fn add_copies(stock: &mut HashMap<String, i32>, title: &str, extra: i32) {
    let count = stock.entry(String::from(title)).or_insert(0);
    *count += extra;
    // MISTAKE E0368: `+=` does not work on `&mut i32` itself.
    //~ count += 1;
}

/// [8.3.9] Count the words searched for at the catalogue terminal.
/// `split_whitespace` yields slices of `searches`, so no text is copied.
pub fn count_searches(searches: &str) -> HashMap<&str, i32> {
    let mut counts = HashMap::new();
    for word in searches.split_whitespace() {
        let count = counts.entry(word).or_insert(0);
        *count += 1;
    }
    counts
}

/// [8.3.10] The default hasher is SipHash-based and randomly keyed, which
/// resists denial-of-service attacks. You can choose another `BuildHasher`
/// (a trait, Chapter 10). This one has FIXED keys: repeatable hashes, but
/// weaker protection. It is here to show the syntax, not for speed.
pub type FixedMap = HashMap<String, i32, BuildHasherDefault<DefaultHasher>>;

pub fn fixed_hasher_map() -> FixedMap {
    let mut map = FixedMap::default(); // `new` exists only for the default
    map.insert(String::from("Dune"), 3);
    map
}
```

### `library_collections/src/main.rs`

```rust
//! A guided tour: `cargo run`. Section numbers match the library code.

use library_collections::{hash_maps, strings, vectors};
use std::collections::HashMap;

fn main() {
    println!("== 8.1 Vectors ==");
    let mut shelf = vectors::empty_shelf();
    vectors::acquire(&mut shelf, "Dune");
    vectors::acquire(&mut shelf, "Emma");
    println!("Indexed: {}", vectors::title_at(&shelf, 0));
    println!("{}", vectors::describe_slot(&shelf, 100));

    let mut pages = vectors::starting_page_counts();
    let first = vectors::first_then_add(&mut pages, 200);
    vectors::add_appendix(&mut pages, 10);
    println!(
        "First was {first:?}; total {}",
        vectors::total_pages(&pages)
    );
    for cell in &vectors::sample_row() {
        println!("  {}", vectors::describe_cell(cell));
    }
    println!("Lent: {:?}", vectors::lend_last(&mut shelf));
    println!("Temporary display held {}", vectors::temporary_display());

    println!("\n== 8.2 Strings ==");
    let (a, b, c) = strings::new_labels();
    println!("{a} / {b} / {c}");
    for sign in &strings::welcome_signs() {
        let (bytes, chars) = strings::bytes_and_chars(sign);
        println!("{sign}: {bytes} bytes, {chars} chars");
    }
    println!("{}", strings::shelf_code("SF"));
    let author = String::from("Jane Austen");
    let label = strings::join_with_plus(String::from("Emma"), &author);
    println!("{label}");
    println!("{}", strings::catalogue_label(&b, &c, &author));
    println!("len(Hola) = {}", strings::byte_length("Hola"));
    println!("Clusters: {:?}", strings::NAMASTE_CLUSTERS);
    println!("Slice: {}", strings::spine_label("Здравствуйте", 4));
    println!("Chars: {}", strings::first_chars("Здравствуйте", 3));
    for b in "Зд".bytes() {
        print!("{b} ");
    }
    println!();
    println!("{:?}", strings::retitle("Old Atlas", "Old", "New"));

    println!("\n== 8.3 Hash maps ==");
    let mut stock = hash_maps::opening_stock();
    hash_maps::set_copies(&mut stock, "Dune", 5);
    hash_maps::ensure_listed(&mut stock, "Emma");
    hash_maps::ensure_listed(&mut stock, "Ulysses");
    hash_maps::add_copies(&mut stock, "Emma", 2);
    println!("{:?}", hash_maps::stock_report(&stock));
    println!(
        "Copies of Beloved: {}",
        hash_maps::copies_of(&stock, "Beloved")
    );

    let mut loans = HashMap::new();
    hash_maps::register_loan(&mut loans, String::from("Asha"), 14);
    println!("Loans: {loans:?}");
    println!("{:?}", hash_maps::borrowed_index("Emma", "Austen"));
    println!("{:?}", hash_maps::count_searches("dune emma dune"));
    println!("{:?}", hash_maps::fixed_hasher_map());
}
```

### `library_collections/tests/library_tour.rs`

```rust
//! Integration tests. Testing is taught in Chapter 11; here you only need to
//! know that `#[test]` marks a test and `#[should_panic]` expects a panic.

use library_collections::{hash_maps, strings, vectors};
use std::collections::HashMap;

#[test]
fn vectors_grow_read_and_shrink() {
    let mut shelf = vectors::empty_shelf();
    assert!(shelf.is_empty());
    vectors::acquire(&mut shelf, "Dune");
    assert_eq!(vectors::title_at(&shelf, 0), "Dune");
    assert_eq!(vectors::describe_slot(&shelf, 0), "Slot 0: Dune");
    assert_eq!(
        vectors::describe_slot(&shelf, 9),
        "No slot 9; the shelf has 1 books"
    );
    assert_eq!(vectors::lend_last(&mut shelf), Some(String::from("Dune")));
    assert_eq!(vectors::lend_last(&mut shelf), None);
    assert_eq!(vectors::temporary_display(), 2);
}

#[test]
fn vectors_iterate_and_mix_kinds() {
    let mut pages = vectors::starting_page_counts();
    assert_eq!(vectors::first_then_add(&mut pages, 3), Some(100));
    vectors::add_appendix(&mut pages, 1);
    assert_eq!(pages, vec![101, 321, 58, 4]);
    assert_eq!(vectors::total_pages(&pages), 484);
    let row = vectors::sample_row();
    assert_eq!(vectors::describe_cell(&row[0]), "title Emma");
    assert_eq!(vectors::describe_cell(&row[1]), "474 pages");
    assert_eq!(vectors::describe_cell(&row[2]), "price 10.12");
}

// [8.1.4] Out-of-bounds indexing compiles, then panics.
#[test]
#[should_panic(expected = "index out of bounds")]
fn indexing_past_the_end_panics() {
    let shelf = vectors::empty_shelf();
    vectors::title_at(&shelf, 100);
}

#[test]
fn strings_are_created_and_combined() {
    let (a, b, c) = strings::new_labels();
    assert_eq!(
        (a.as_str(), b.as_str(), c.as_str()),
        ("New arrivals", "Fiction", "History")
    );
    assert_eq!(strings::shelf_code("SF"), "SF-A1");
    let author = String::from("Austen");
    let label = strings::join_with_plus(String::from("Emma"), &author);
    assert_eq!(label, "Emma by Austen");
    assert_eq!(
        strings::catalogue_label(&b, &c, &author),
        "Fiction-History-Austen"
    );
}

#[test]
fn strings_are_utf8() {
    assert_eq!(strings::welcome_signs().len(), 6);
    assert_eq!(strings::byte_length("Hola"), 4);
    assert_eq!(strings::byte_length("Здравствуйте"), 24);
    assert_eq!(strings::bytes_and_chars("नमस्ते"), (18, 6));
    assert_eq!(strings::NAMASTE_CLUSTERS.concat(), "नमस्ते");
    assert_eq!(strings::spine_label("Здравствуйте", 4), "Зд");
    assert_eq!(strings::first_chars("Здравствуйте", 3), "Здр");
    assert_eq!(strings::first_chars("Hi", 10), "Hi");
    assert_eq!(
        strings::retitle("Old Atlas", "Old", "New"),
        Some(String::from("New Atlas"))
    );
    assert_eq!(strings::retitle("Atlas", "Old", "New"), None);
}

// [8.2.11] Slicing inside a character compiles, then panics.
#[test]
#[should_panic(expected = "char boundary")]
fn slicing_inside_a_character_panics() {
    strings::spine_label("Здравствуйте", 1);
}

#[test]
fn hash_maps_insert_and_update() {
    let mut stock = hash_maps::opening_stock();
    assert_eq!(hash_maps::copies_of(&stock, "Dune"), 3);
    assert_eq!(hash_maps::copies_of(&stock, "Beloved"), 0);
    hash_maps::set_copies(&mut stock, "Dune", 5);
    hash_maps::ensure_listed(&mut stock, "Dune");
    hash_maps::ensure_listed(&mut stock, "Ulysses");
    hash_maps::add_copies(&mut stock, "Emma", 2);
    assert_eq!(
        hash_maps::stock_report(&stock),
        vec!["Dune: 5", "Emma: 5", "Ulysses: 1"]
    );
}

#[test]
fn hash_maps_own_borrow_count_and_hash() {
    let mut loans = HashMap::new();
    hash_maps::register_loan(&mut loans, String::from("Asha"), 14);
    assert_eq!(loans.get("Asha"), Some(&14));
    let index = hash_maps::borrowed_index("Emma", "Austen");
    assert_eq!(index.get("Emma"), Some(&"Austen"));
    let counts = hash_maps::count_searches("dune emma  dune");
    assert_eq!(counts.get("dune"), Some(&2));
    assert_eq!(counts.get("emma"), Some(&1));
    assert_eq!(hash_maps::fixed_hasher_map().get("Dune"), Some(&3));
}
```

## 4. Commands

```bash
cd library_collections
cargo build
cargo test                                   # 8 integration tests
cargo run                                    # guided tour
cargo clippy --all-targets -- -D warnings    # optional lint
```

Cargo creates `Cargo.lock` on the first build. Hash map print order can differ between runs, which is expected.

## 5. Exercises

1. **Easy (vectors):** write `median_pages(pages: &[i32]) -> Option<i32>`. Sort a copy, return `None` if it's empty, and take the lower middle value for even lengths.
2. **Medium (hash maps):** write `most_borrowed(loans: &[String]) -> Option<String>`. Count each title with `entry`, and break ties alphabetically so the answer is predictable.
3. **Harder (strings):** convert a title to Pig Latin. `first` becomes `irst-fay` and `apple` becomes `apple-hay`. Use `chars()`, and check that a title starting with a non-ASCII letter doesn't panic.
4. **Hardest (all three):** accept commands such as `Add Dune to SciFi` and store them in a `HashMap<String, Vec<String>>`. List one section, or every section, in alphabetical order, and handle bad commands without panicking.

## 6. Summary table

| Concept | File (in `src/`) | Explanation |
|---|---|---|
| Collections overview | `lib.rs` | Heap data that can grow |
| `Vec::new`, `vec!` | `vectors.rs` | Create empty or filled vectors |
| `push`, `pop` | `vectors.rs` | Add or remove at the end |
| Indexing and `get` | `vectors.rs` | Panic versus `None` |
| Vector borrowing | `vectors.rs` | Growth may move elements |
| Vector iteration | `vectors.rs` | Read with `&`, change with `&mut` |
| Enum in a vector | `vectors.rs` | One type, several kinds of data |
| Drop | `vectors.rs` | Elements are freed with the vector |
| `str` and `String` creation | `strings.rs` | Borrowed versus owned text |
| `push_str`, `push` | `strings.rs` | Append a slice or a character |
| `+`, `format!` | `strings.rs` | Move and reuse, or only borrow |
| UTF-8, no indexing | `strings.rs` | Bytes aren't letters |
| Graphemes, slicing, iteration | `strings.rs` | Choose your unit and respect boundaries |
| `contains`, `replace` | `strings.rs` | Safe search and substitution |
| `HashMap` creation and `get` | `hash_maps.rs` | Look up values by key |
| Map iteration | `hash_maps.rs` | Order is arbitrary |
| Map ownership | `hash_maps.rs` | Copy, move or borrow |
| Overwrite, `or_insert`, update | `hash_maps.rs` | Three ways to treat a key |
| Hashers | `hash_maps.rs` | The default trades some speed for attack resistance |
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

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

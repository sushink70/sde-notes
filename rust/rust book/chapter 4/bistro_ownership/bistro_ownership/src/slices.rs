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

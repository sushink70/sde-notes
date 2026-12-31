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

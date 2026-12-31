//! [9.3] To `panic!` or not to `panic!`.
//!
//! Default to `Result`: the caller can still choose to panic, but a panic
//! takes that choice away. Panic when the program is in a bad state (a broken
//! assumption or invalid value) AND at least one of these holds: it is
//! unexpected, later code relies on it not happening, or types cannot rule it
//! out. Also panic if continuing would be insecure or harmful.
//! `unwrap`/`expect` are fine in examples, prototypes and tests.

use std::net::IpAddr;

/// [9.3] A validated type. WHY: check once, here, instead of in every function.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShelfNumber {
    value: i32, // private, so outside code cannot skip the check
}

impl ShelfNumber {
    /// # Panics
    /// Panics unless `value` is in 1..=100. WHY: calling this with anything
    /// else is a bug in the caller. Document the contract like this.
    pub fn new(value: i32) -> ShelfNumber {
        if !(1..=100).contains(&value) {
            panic!("Shelf number must be between 1 and 100, got {value}.");
        }
        ShelfNumber { value }
    }

    /// Getter: read access without write access.
    pub fn value(&self) -> i32 {
        self.value
    }
}

/// [9.3] Bad user input is expected, so return `Result`, do not panic.
pub fn parse_shelf(input: &str) -> Result<ShelfNumber, String> {
    let number: i32 = match input.trim().parse() {
        Ok(n) => n,
        Err(_) => return Err(format!("'{input}' is not a number")),
    };
    if !(1..=100).contains(&number) {
        return Err(format!("shelf {number} does not exist"));
    }
    Ok(ShelfNumber::new(number))
}

/// [9.3] Skip bad entries and ask again, like the guessing game's `continue`.
pub fn first_valid_shelf(requests: &[&str]) -> Option<ShelfNumber> {
    for request in requests {
        match parse_shelf(request) {
            Ok(shelf) => return Some(shelf),
            Err(_) => continue,
        }
    }
    None
}

/// [9.3] The type does the checking. WHY: a `ShelfNumber` is always valid and
/// is never "missing" (it is not an `Option`), so there is nothing to test.
pub fn shelf_label(shelf: ShelfNumber) -> String {
    format!("Shelf {:03}", shelf.value())
}

/// [9.3] You know more than the compiler: `parse` returns `Result`, but this
/// literal is valid. WHY `expect`: the message records that assumption.
pub fn catalog_server() -> IpAddr {
    "127.0.0.1"
        .parse()
        .expect("Hardcoded IP address should be valid")
}

/// [9.3] External code gave us an impossible state we cannot repair.
/// `u32` already rules out negative counts, so only zero needs a check.
///
/// # Panics
/// Panics if the supplier reports a delivery of zero copies.
pub fn accept_delivery(stock: u32, delivered_by_supplier: u32) -> u32 {
    assert!(delivered_by_supplier > 0, "supplier sent an empty delivery");
    stock + delivered_by_supplier
}

// [9.3] MISTAKES:
//
// E0451, the field is private outside this module (try it in main.rs):
//     let s = ShelfNumber { value: 500 };
//
// E0616, reading it directly fails too; use `value()`:
//     let n = ShelfNumber::new(5).value;
//
// Compiles, but panics at run time:
//     ShelfNumber::new(500);
//     // "Shelf number must be between 1 and 100, got 500."

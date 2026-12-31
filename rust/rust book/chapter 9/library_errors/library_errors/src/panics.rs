//! [9.1] Unrecoverable errors: `panic!`.

/// [9.1] Explicit panic. WHY: a negative stock means our own bookkeeping is
/// broken, and carrying on would only spread the bad data.
///
/// # Panics
/// Panics if more copies are on loan than the library owns.
pub fn copies_on_shelf(owned: u32, on_loan: u32) -> u32 {
    if on_loan > owned {
        panic!("corrupt ledger: {on_loan} on loan but only {owned} owned");
    }
    owned - on_loan
}

/// [9.1] Implicit panic: `[]` must return an element, and for a bad index
/// there is no correct one. WHY panic: C would read neighbouring memory here
/// (a buffer overread), which is a security hole. Rust refuses to continue.
///
/// # Panics
/// Panics if `index >= shelf.len()`.
pub fn title_at<'a>(shelf: &[&'a str], index: usize) -> &'a str {
    // The `'a` lifetime is from Chapter 10: the title borrows from the shelf data.
    shelf[index]
}

// [9.1] MISTAKE (compiles, panics at run time):
//     let shelf = vec!["Emma", "Dune", "Kim"];
//     let book = shelf[99];
//     // "index out of bounds: the len is 3 but the index is 99"
// Run with RUST_BACKTRACE=1 and read from the top until you reach the first
// file you wrote. That line is where to start investigating.

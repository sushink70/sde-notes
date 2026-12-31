//! [9.2] `main` can return any type implementing `std::process::Termination`.
//! (Implementing traits is Chapter 10.)

use std::process::{ExitCode, Termination};

struct ClosingReport {
    books_missing: u8,
}

impl Termination for ClosingReport {
    // WHY: we choose what the operating system sees as the exit code.
    fn report(self) -> ExitCode {
        println!("Books missing: {}", self.books_missing);
        ExitCode::from(self.books_missing)
    }
}

fn main() -> ClosingReport {
    ClosingReport { books_missing: 0 }
}

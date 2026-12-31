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

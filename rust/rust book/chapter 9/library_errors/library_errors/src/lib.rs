//! A small town library that teaches Chapter 9: Error Handling.
//!
//! [9.0] Rust has no exceptions. It separates two kinds of failure:
//! recoverable ones are values (`Result<T, E>`) the caller must deal with,
//! unrecoverable ones are bugs, and `panic!` stops execution.

pub mod error;       // [9.2] one error type for many causes
pub mod panics;      // [9.1]
pub mod recoverable; // [9.2]
pub mod validation;  // [9.3]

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

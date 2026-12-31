//! [9.2] A custom error type, so that `?` can unify different failures.

use std::error::Error;
use std::fmt;
use std::io;
use std::num::ParseIntError;

#[derive(Debug)]
pub enum LibraryError {
    Io(io::Error),
    BadNumber(ParseIntError),
    UnknownBook(String),
}

// [9.2] `?` calls `From::from` on the error it returns early. WHY: these two
// impls let one function use `?` on I/O and on parsing with no extra code.
// (Writing trait impls is Chapter 10.)
impl From<io::Error> for LibraryError {
    fn from(e: io::Error) -> Self {
        LibraryError::Io(e)
    }
}

impl From<ParseIntError> for LibraryError {
    fn from(e: ParseIntError) -> Self {
        LibraryError::BadNumber(e)
    }
}

// Chapter 10 (traits): `Display` + `Error` let this type go into the
// `Box<dyn Error>` used by `main`.
impl fmt::Display for LibraryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LibraryError::Io(e) => write!(f, "file problem: {e}"),
            LibraryError::BadNumber(e) => write!(f, "not a number: {e}"),
            LibraryError::UnknownBook(t) => write!(f, "no such book: {t}"),
        }
    }
}

impl Error for LibraryError {}

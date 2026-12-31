//! [9.2] Recoverable errors: `Result<T, E>` is `Ok(T)` or `Err(E)`.
//! `T` and `E` are generic parameters (Chapter 10). `Result`, `Ok` and `Err`
//! are in the prelude, so no `use` is needed.

use std::fs::{self, File};
use std::io::{self, ErrorKind, Read};
use std::path::Path;

use crate::error::LibraryError;

/// [9.2] `match`, with a nested match on `ErrorKind`.
/// WHY: a missing catalog is normal on day one, so we create it. Other
/// failures (such as permissions) cannot be fixed here.
///
/// # Panics
/// Panics if the catalog cannot be opened or created.
pub fn open_or_create_catalog(path: &Path) -> File {
    match File::open(path) {
        Ok(file) => file,
        Err(error) => match error.kind() {
            ErrorKind::NotFound => match File::create(path) {
                Ok(new_file) => new_file, // note: this handle is write-only
                Err(e) => panic!("Problem creating the catalog: {e:?}"),
            },
            _ => panic!("Problem opening the catalog: {error:?}"),
        },
    }
}

/// [9.2] Same logic with `unwrap_or_else` and closures (closures: Chapter 13).
/// WHY: less nesting.
pub fn open_or_create_concise(path: &Path) -> File {
    File::open(path).unwrap_or_else(|error| {
        if error.kind() == ErrorKind::NotFound {
            File::create(path).unwrap_or_else(|e| panic!("Problem creating: {e:?}"))
        } else {
            panic!("Problem opening: {error:?}")
        }
    })
}

/// [9.2] `unwrap`: the value, or a panic with a generic message.
pub fn open_unwrap(path: &Path) -> File {
    File::open(path).unwrap()
}

/// [9.2] `expect`: like `unwrap`, but WHY we expected success goes in the
/// message. Preferred in production code.
pub fn open_expect(path: &Path) -> File {
    File::open(path).expect("the catalog ships with the library system")
}

/// [9.2] Propagation by hand. WHY: the caller knows better than we do whether
/// a missing name should mean retry, use a default, or give up.
pub fn read_librarian_long(path: &Path) -> Result<String, io::Error> {
    let mut file = match File::open(path) {
        Ok(f) => f,
        Err(e) => return Err(e), // early return to the caller
    };
    let mut name = String::new();
    match file.read_to_string(&mut name) {
        Ok(_) => Ok(name),
        Err(e) => Err(e), // last expression, so no `return`
    }
}

/// [9.2] The `?` operator: unwrap `Ok`, or return `Err` early.
pub fn read_librarian_question(path: &Path) -> Result<String, io::Error> {
    let mut file = File::open(path)?;
    let mut name = String::new();
    file.read_to_string(&mut name)?;
    Ok(name)
}

/// [9.2] Chaining after `?`. WHY: the file variable was only a stepping stone.
pub fn read_librarian_chained(path: &Path) -> Result<String, io::Error> {
    let mut name = String::new();
    File::open(path)?.read_to_string(&mut name)?;
    Ok(name)
}

/// [9.2] `fs::read_to_string`. WHY: the standard library already does it all.
pub fn read_librarian_shortest(path: &Path) -> Result<String, io::Error> {
    fs::read_to_string(path)
}

/// [9.2] `?` converts both `io::Error` and `ParseIntError` through `From`.
pub fn read_member_count(path: &Path) -> Result<u32, LibraryError> {
    let text = fs::read_to_string(path)?;
    let count = text.trim().parse()?;
    Ok(count)
}

/// [9.2] `?` on `Option`: `None` returns early. Returns the last letter of the
/// first title in a newline-separated list.
pub fn last_char_of_first_title(list: &str) -> Option<char> {
    list.lines().next()?.chars().last()
}

/// [9.2] `ok_or_else` turns `Option` into `Result`. WHY: `?` never converts
/// between the two on its own. (`ok_or_else` takes a closure: Chapter 13.
/// The book names its simpler sibling, `ok_or`.)
pub fn shelf_position(shelf: &[&str], title: &str) -> Result<usize, LibraryError> {
    // `.iter().position(..)` is an iterator method from Chapter 13.
    let index = shelf
        .iter()
        .position(|t| *t == title)
        .ok_or_else(|| LibraryError::UnknownBook(title.to_string()))?;
    Ok(index)
}

/// [9.2] `ok` turns `Result` into `Option`, discarding the reason.
/// WHY: useful only when the caller does not care why it failed.
pub fn parse_year(text: &str) -> Option<u32> {
    text.trim().parse().ok()
}

// [9.2] MISTAKES. Uncomment one at a time and run `cargo build`.
//
// E0308, a `Result` is not a `File`; handle it first:
//     fn a() { let f: File = File::open("catalog.txt"); }
//
// E0004, `match` must cover `Err` too:
//     fn b() { match File::open("catalog.txt") { Ok(_) => {} } }
//
// E0277, `?` needs a function that returns `Result` or `Option`:
//     fn c() { let f = File::open("catalog.txt")?; }
//
// E0277, `?` does not turn an `Option` into a `Result`:
//     fn d(s: &str) -> Result<char, io::Error> { Ok(s.chars().next()?) }
//
// Compiles, but panics if the file is missing:
//     File::open("no_such_file").unwrap();
//     // "called `Result::unwrap()` on an `Err` value: Os { code: 2, .. }"

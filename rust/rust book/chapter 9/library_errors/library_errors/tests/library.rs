//! Integration tests (Chapter 11). [9.3] In tests, `unwrap` and `expect` are
//! right: a panic is how a test fails.

use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

use library_errors::error::LibraryError;
use library_errors::{panics, recoverable as rec, validation as val};

/// A path unique to this test run; any old file is removed.
fn temp(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("lib_{}_{name}", std::process::id()));
    let _ = fs::remove_file(&path); // "not found" is fine to ignore here
    path
}

#[test]
fn stock_is_counted() {
    assert_eq!(panics::copies_on_shelf(3, 1), 2);
    assert_eq!(panics::title_at(&["Emma"], 0), "Emma");
}

#[test]
#[should_panic(expected = "corrupt ledger")]
fn corrupt_ledger_panics() {
    panics::copies_on_shelf(1, 2);
}

#[test]
#[should_panic(expected = "index out of bounds")]
fn bad_index_panics() {
    panics::title_at(&["Emma"], 99);
}

#[test]
fn catalog_is_created_when_missing() {
    for (name, open) in [
        ("match.txt", rec::open_or_create_catalog as fn(&std::path::Path) -> fs::File),
        ("closure.txt", rec::open_or_create_concise),
    ] {
        let path = temp(name);
        open(&path); // creates
        assert!(path.exists());
        open(&path); // opens
        rec::open_unwrap(&path);
        rec::open_expect(&path);
    }
}

#[test]
#[should_panic(expected = "called `Result::unwrap()`")]
fn unwrap_panics_on_missing_file() {
    rec::open_unwrap(&temp("unwrap.txt"));
}

#[test]
#[should_panic(expected = "ships with the library")]
fn expect_uses_our_message() {
    rec::open_expect(&temp("expect.txt"));
}

#[test]
fn all_four_readers_agree() {
    let good = temp("name.txt");
    fs::write(&good, "Asha").unwrap();
    let missing = temp("missing.txt");
    for read in [
        rec::read_librarian_long,
        rec::read_librarian_question,
        rec::read_librarian_chained,
        rec::read_librarian_shortest,
    ] {
        assert_eq!(read(&good).unwrap(), "Asha");
        assert_eq!(read(&missing).unwrap_err().kind(), ErrorKind::NotFound);
    }
}

// A test may return `Result`, so `?` works (Chapter 11).
#[test]
fn errors_are_converted_by_from() -> Result<(), LibraryError> {
    let path = temp("members.txt");
    assert!(matches!(rec::read_member_count(&path), Err(LibraryError::Io(_))));
    fs::write(&path, "many")?;
    assert!(matches!(rec::read_member_count(&path), Err(LibraryError::BadNumber(_))));
    fs::write(&path, "12\n")?;
    assert_eq!(rec::read_member_count(&path)?, 12);
    Ok(())
}

#[test]
fn option_and_result_conversions() {
    assert_eq!(rec::last_char_of_first_title("Dune\nEmma"), Some('e'));
    assert_eq!(rec::last_char_of_first_title(""), None);
    assert_eq!(rec::last_char_of_first_title("\nEmma"), None);
    assert_eq!(rec::shelf_position(&["Emma", "Dune"], "Dune").unwrap(), 1);
    assert!(rec::shelf_position(&[], "Dune").is_err());
    assert_eq!(rec::parse_year("1965"), Some(1965));
    assert_eq!(rec::parse_year("long ago"), None);
}

#[test]
fn input_is_validated() {
    assert_eq!(val::parse_shelf("1").unwrap().value(), 1);
    assert_eq!(val::parse_shelf("100").unwrap().value(), 100);
    for bad in ["0", "101", "-3", "poetry"] {
        assert!(val::parse_shelf(bad).is_err(), "{bad} should be rejected");
    }
    let shelf = val::first_valid_shelf(&["x", "500", "7"]).unwrap();
    assert_eq!(val::shelf_label(shelf), "Shelf 007");
    assert!(val::first_valid_shelf(&[]).is_none());
    assert!(val::catalog_server().is_loopback());
    assert_eq!(val::accept_delivery(2, 3), 5);
}

#[test]
#[should_panic(expected = "between 1 and 100")]
fn contract_violation_panics() {
    val::ShelfNumber::new(0);
}

#[test]
#[should_panic(expected = "empty delivery")]
fn empty_delivery_panics() {
    val::accept_delivery(2, 0);
}

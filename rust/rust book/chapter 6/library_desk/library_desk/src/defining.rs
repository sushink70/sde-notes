//! 6.1 Defining an Enum

// 6.1: An enum lists every possible variant of one type.
// WHY: an item is a book OR a DVD, never both, and never anything else.
//
// LATER CHAPTERS (5 appendix / 10): `derive` generates code so values can be
// printed with `{:?}` (Debug) and compared in tests (PartialEq).
#[derive(Debug, PartialEq)]
pub enum MediaKind {
    Book,
    Dvd,
}

// 6.1: Both variants have the SAME type, `MediaKind`.
// WHY: one function can accept either of them.
pub fn shelving_area(kind: MediaKind) -> &'static str {
    // `&'static str` is text built into the program (lifetimes: chapter 10).
    match kind {
        MediaKind::Book => "stacks",
        MediaKind::Dvd => "media corner",
    }
}

// MISTAKE (E0425): variants are namespaced, so the bare name is not in scope.
// pub fn bad_kind() -> MediaKind { Book }

// 6 (Summary): a custom type means only valid values can be passed in.
// MISTAKE (E0308): a string is not a `MediaKind`, even if it says "book".
// pub fn bad_area() -> &'static str { shelving_area("book") }

// 6.1: An enum stored beside its data in a struct (like Listing 6-1).
// WHY show it: it works, but the next enum says the same thing more directly.
pub struct CatalogueCard {
    pub kind: MediaKind,
    pub title: String,
}

// 6.1: Data lives directly inside each variant.
// WHY: no wrapper struct, and the title cannot be separated from its kind.
#[derive(Debug, PartialEq)]
pub enum Item {
    Book(String),
    Dvd(String),
}

// 6.1: Each variant name is also a constructor function.
// WHY it matters: `Item::Book` can be used wherever a function is expected.
pub fn new_book(title: &str) -> Item {
    let make: fn(String) -> Item = Item::Book; // `fn` pointer type: chapter 20
    make(String::from(title))
}

// MISTAKE (E0308): the variant wants a `String`, not a `&str`.
// pub fn bad_book() -> Item { Item::Book("Emma") }

// 6.1: Variants may hold different types and different amounts of data.
// WHY: a struct would force every shelf mark to have the same fields.
#[derive(Debug, PartialEq)]
pub enum ShelfMark {
    Dewey(u16, u16), // class and decimal part, e.g. 823 and 7
    Archive(String), // free-form box label
}

// 6.1: Any kind of data can go in a variant, including structs and enums.
#[derive(Debug, PartialEq)]
pub struct DamageReport {
    pub pages_torn: u32,
}

#[derive(Debug, PartialEq)]
pub enum Condition {
    Good,
    Damaged(DamageReport), // a struct inside a variant
}

#[derive(Debug, PartialEq)]
pub enum Event {
    Borrowed(MediaKind), // an enum inside a variant
    Returned(Condition), // an enum that itself holds a struct
}

// 6.1: The standard library defines `IpAddr`. Ours does not clash with it,
// because we never bring `std::net::IpAddr` into scope.
// The library's catalogue terminals need network addresses.
// The real one puts a struct in each variant: V4(Ipv4Addr), V6(Ipv6Addr).
#[derive(Debug, PartialEq)]
pub enum IpAddr {
    V4(u8, u8, u8, u8), // four numbers that must each be 0 to 255
    V6(String),
}

// MISTAKE (E0255): importing the standard one too makes the name ambiguous.
// use std::net::IpAddr;

// 6.1: Unit, named-field, single-value and tuple variants in one enum.
// WHY not four structs: they would be four types, and `handle` below
// could not accept all of them.
#[derive(Debug, PartialEq)]
pub enum DeskRequest {
    Close,                       // like a unit struct
    Move { aisle: u8, bay: u8 }, // like a struct with named fields
    Note(String),                // like a tuple struct with one field
    SetDueDate(u16, u8, u8),     // like a tuple struct with three fields
}

// 6.1: Enums can have methods, just like structs.
impl DeskRequest {
    // `&self` is the particular variant the method was called on.
    pub fn handle(&self) -> String {
        match self {
            DeskRequest::Close => String::from("Desk closed"),
            DeskRequest::Move { aisle, bay } => format!("Go to aisle {aisle}, bay {bay}"),
            DeskRequest::Note(text) => format!("Note: {text}"),
            DeskRequest::SetDueDate(y, m, d) => format!("Due {y}-{m:02}-{d:02}"),
        }
    }
}

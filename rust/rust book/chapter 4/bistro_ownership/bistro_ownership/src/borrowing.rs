//! Section 4.2: References and Borrowing
//!
//! 4.2 The rules:
//!   1. Either ONE mutable reference OR any number of immutable references.
//!   2. References must always be valid.

/// 4.2 `&` borrows: read a value without owning it, like reading a menu that
/// stays the restaurant's. WHY nothing is dropped here: we are not the owner.
///
/// `&String` mirrors the book. Section 4.3 explains why `&str` is better, so
/// the lint that says so is silenced.
#[allow(clippy::ptr_arg)]
pub fn menu_length(menu: &String) -> usize {
    // MISTAKE E0596: references are immutable by default.
    //- menu.push_str(", payasam");
    menu.len()
}

/// 4.2 `&mut` borrows with permission to change the value.
/// WHY it is in the signature: callers can see that the order may change.
pub fn add_item(order: &mut String, item: &str) {
    order.push_str(", ");
    order.push_str(item);
}

/// 4.2 `*` dereferences: follow the reference to the number itself.
/// LATER CHAPTERS: the book covers `*` properly in chapters 8 and 15.
pub fn seat_one_more(guests: &mut u32) {
    *guests += 1;
}

/// 4.2 Only one mutable borrow at a time.
/// WHY: it prevents data races, which need all three of: two or more pointers
/// to the same data, at least one writing, and no synchronisation.
pub fn two_waiters_take_turns() -> String {
    let mut pad = String::from("table 4");

    {
        let first = &mut pad;
        add_item(first, "poha");
    } // `first` ends here

    let second = &mut pad;
    add_item(second, "chai");

    // MISTAKE E0499: two mutable borrows alive at once.
    //- let a = &mut pad;
    //- let b = &mut pad;
    //- println!("{a} {b}");

    pad
}

/// 4.2 Many readers are fine, and a reference's scope ends at its LAST USE,
/// not at the closing brace. WHY: once readers are done, a writer is safe.
pub fn read_then_edit() -> (usize, String) {
    let mut board = String::from("specials");

    let guest1 = &board;
    let guest2 = &board;
    let seen = guest1.len() + guest2.len(); // last use of both

    let chef = &mut board; // allowed
    chef.push_str(": biryani");

    // MISTAKE E0502: writing while a reader is still in use.
    //- let reader = &board;
    //- let writer = &mut board;
    //- println!("{reader} {writer}");

    // MISTAKE E0505: moving a value while it is borrowed. (E0382 follows,
    // because `board` is also used after the move.)
    //- let reader = &board;
    //- let gone = board;
    //- println!("{reader} {gone}");

    (seen, board)
}

// 4.2 Dangling references: the compiler refuses to return a reference to a
// local. WHY: the local is dropped at the end of the function.
// MISTAKE E0106: missing lifetime specifier (lifetimes are chapter 10).
//- pub fn dangle() -> &String {
//-     let soup = String::from("rasam");
//-     &soup
//- }

/// 4.2 The fix: return the owned value, which moves it out.
pub fn no_dangle() -> String {
    String::from("rasam")
}

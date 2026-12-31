//! 6.2 The `match` Control Flow Construct

use crate::defining::{Condition, Item, MediaKind}; // `use`: chapter 7

// 6.2: `match` tries arms from top to bottom and runs the first that fits.
// Each arm is `pattern => code`. Unlike `if`, the value need not be a `bool`.
// 6.2: `match` is an expression, so the chosen arm's value is returned.
pub fn loan_days(kind: MediaKind) -> u8 {
    match kind {
        // 6.2: several statements need braces; the last expression is the value.
        // The comma after a braced arm is optional.
        MediaKind::Book => {
            println!("Enjoy your reading!");
            21
        }
        MediaKind::Dvd => 7,
    }
}

// 6.2: Patterns can bind to the data inside a variant.
// WHY: this is how you get the title out of an `Item`.
pub fn describe(item: &Item) -> String {
    match item {
        Item::Book(title) => format!("Book: {title}"),
        Item::Dvd(title) => format!("DVD: {title}"),
    }
}

// 6.2: Bindings work at each level: first the variant, then its struct.
pub fn damage_fee_cents(condition: &Condition) -> u32 {
    match condition {
        Condition::Good => 0,
        Condition::Damaged(report) => {
            // `{report:?}` needs `derive(Debug)` on `DamageReport`.
            println!("Damage found: {report:?}");
            report.pages_torn * 50
        }
    }
}

// 6.2: Matching on `Option<T>`: handle "nothing", or bind the value.
// Clippy would shorten this; the long form is the lesson.
#[allow(clippy::manual_map)]
pub fn renew(renewals_so_far: Option<u8>) -> Option<u8> {
    match renewals_so_far {
        None => None, // no loan, so there is nothing to renew
        Some(count) => Some(count + 1),
    }
}

// 6.2: Matches are EXHAUSTIVE: every possible value needs an arm.
// WHY: forgetting a case becomes a compile error, not a surprise at the desk.
// MISTAKE (E0004): this match has no arm for `None`.
// pub fn bad_renew(x: Option<u8>) -> Option<u8> { match x { Some(n) => Some(n + 1) } }

// 6.2: Catch-all with a name, for when the other value is needed.
// Raffle: ticket 3 wins a bookmark, ticket 7 a tote bag, others get points.
#[derive(Debug, PartialEq)]
pub enum Prize {
    Bookmark,
    ToteBag,
    Points(u8),
}

pub fn raffle(ticket: u8) -> Prize {
    match ticket {
        3 => Prize::Bookmark,
        7 => Prize::ToteBag,
        // Must be LAST, because it matches everything.
        other => Prize::Points(other),
    }
}

// RUNTIME MISTAKE (compiles with an `unreachable_patterns` warning):
// if `other => ...` were the FIRST arm, tickets 3 and 7 would only get points,
// because the later arms could never run.

// 6.2: `_` matches anything but binds nothing.
// WHY: it says "I ignore this value on purpose", with no unused warning.
pub fn can_enter(card_digit: u8) -> &'static str {
    match card_digit {
        0 => "staff",
        _ => "public",
    }
}

// 6.2: `_ => ()` means "do nothing". `()` is the unit value.
// Clippy would shorten this; the long form is the lesson.
#[allow(clippy::single_match)]
pub fn stamp_if_first_visit(visit: u32, stamps: &mut u32) {
    // `&mut` lets us change the caller's number (chapter 4).
    match visit {
        1 => *stamps += 1,
        _ => (),
    }
}

// RUNTIME MISTAKE: `_` on your own enum hides future variants. If `MediaKind`
// gained `Magazine`, this would silently call it "not a DVD" with no error.
// Clippy would shorten this; the long form is the lesson.
#[allow(clippy::match_like_matches_macro)]
pub fn is_dvd(kind: MediaKind) -> bool {
    match kind {
        MediaKind::Dvd => true,
        _ => false,
    }
}

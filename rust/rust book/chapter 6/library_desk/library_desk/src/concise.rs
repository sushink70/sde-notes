//! 6.3 Concise Control Flow with `if let` and `let...else`

use crate::defining::Item;

// 6.3: With `match`, caring about one case still needs `_ => ()`.
// Clippy would shorten this; the long form is the lesson.
#[allow(clippy::single_match)]
pub fn announce_with_match(limit: Option<u8>) -> String {
    let mut message = String::new(); // `mut` and `String`: chapters 3 and 8
    match limit {
        Some(max) => message = format!("Limit: {max} loans"),
        _ => (),
    }
    message
}

// 6.3: `if let PATTERN = EXPRESSION` does the same with less noise.
// TRADE-OFF: you lose exhaustive checking. Nothing reminds you about `None`.
pub fn announce_with_if_let(limit: Option<u8>) -> String {
    let mut message = String::new();
    if let Some(max) = limit {
        message = format!("Limit: {max} loans");
    }
    message
}

// MISTAKE (E0425): `max` exists only inside the `if let` block.
// pub fn bad_scope(limit: Option<u8>) -> u8 { if let Some(max) = limit {} max }

// MISTAKE (E0005): a plain `let` cannot use a pattern that might not match.
// pub fn bad_let(limit: Option<u8>) -> u8 { let Some(max) = limit; max }

// 6.3: `else` plays the role of the `_` arm.
pub fn count_non_dvds(item: &Item, count: &mut u32) -> Option<String> {
    if let Item::Dvd(title) = item {
        Some(format!("Unlock the case for {title}"))
    } else {
        *count += 1;
        None
    }
}

// 6.3: Version 1, all the work nested inside `if let`.
// Correct, but the main path is indented and the fallback is far away.
pub fn spine_label_nested(item: &Item) -> Option<String> {
    if let Item::Book(title) = item {
        if title.len() > 10 {
            Some(format!("{title} (long title)"))
        } else {
            Some(format!("{title} (short title)"))
        }
    } else {
        None
    }
}

// 6.3: Version 2, `if let` produces a value or returns early.
// Flatter, but one branch yields a value while the other leaves the function.
pub fn spine_label_early(item: &Item) -> Option<String> {
    let title = if let Item::Book(title) = item {
        title
    } else {
        return None;
    };

    if title.len() > 10 {
        Some(format!("{title} (long title)"))
    } else {
        Some(format!("{title} (short title)"))
    }
}

// 6.3: Version 3, `let...else` keeps the "happy path" unindented.
// `title` is bound in the OUTER scope, for the rest of the function.
pub fn spine_label(item: &Item) -> Option<String> {
    let Item::Book(title) = item else {
        return None; // the `else` block MUST leave this path
    };

    if title.len() > 10 {
        Some(format!("{title} (long title)"))
    } else {
        Some(format!("{title} (short title)"))
    }
}

// MISTAKE (E0308): this `else` block does not return, so execution would
// continue without `title`.
// pub fn bad_else(item: &Item) { let Item::Book(title) = item else { println!("no"); }; }

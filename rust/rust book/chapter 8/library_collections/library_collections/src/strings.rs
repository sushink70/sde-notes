//! [8.2] Strings: labels, signs and titles.

/// [8.2.1] `str` (usually seen as `&str`) is borrowed text; a literal lives in
/// the program binary. `String` is owned, growable UTF-8 from the standard
/// library. [8.2.2] There are three common ways to create one.
pub fn new_labels() -> (String, String, String) {
    let mut blank = String::new(); // empty, to be filled later
    blank.push_str("New arrivals");
    let from_display = "Fiction".to_string(); // any `Display` type has this
    let from_literal = String::from("History"); // same result for a literal
    (blank, from_display, from_literal)
}

/// [8.2.3] Any valid UTF-8 can be stored, so signs work in many languages.
pub fn welcome_signs() -> Vec<String> {
    vec![
        String::from("Welcome"),
        String::from("ಸುಸ್ವಾಗತ"),
        String::from("नमस्ते"),
        String::from("Здравствуйте"),
        String::from("こんにちは"),
        String::from("السلام عليكم"),
    ]
}

/// [8.2.4] `push_str` takes `&str`. WHY: appending only needs to read the
/// suffix, so the caller keeps it. [8.2.5] `push` adds exactly one `char`.
pub fn shelf_code(section: &str) -> String {
    let mut code = String::from(section);
    let suffix = "-A";
    code.push_str(suffix);
    code.push('1');
    // `suffix` is still usable here because it was only borrowed.
    debug_assert_eq!(suffix, "-A");
    // MISTAKE E0308: double quotes make a `&str`, not a `char`.
    //~ code.push("2");
    code
}

/// [8.2.6] `+` calls `add(self, s: &str) -> String`. WHY the left side moves:
/// its buffer is reused for the result. `&author` is `&String`, which deref
/// coercion turns into `&str` (Chapter 15 explains it).
#[allow(clippy::ptr_arg)] // `&String` on purpose, to show the coercion
pub fn join_with_plus(title: String, author: &String) -> String {
    let label = title + " by " + author;
    // MISTAKE E0382: `title` was moved into `+`.
    //~ println!("{title}");
    // MISTAKE E0308: the right side must be `&str`, not `String`.
    //~ let twice = String::from("a") + String::from("b");
    label
}

/// [8.2.7] `format!` returns a new `String` and only borrows its arguments.
/// WHY prefer it: it is easier to read than a chain of `+`.
pub fn catalogue_label(section: &String, shelf: &String, title: &String) -> String {
    format!("{section}-{shelf}-{title}")
}

/// [8.2.9] A `String` wraps a `Vec<u8>`, so `len` counts BYTES, not letters.
/// "Hola" is 4 bytes; "Здравствуйте" is 12 letters but 24 bytes.
pub fn byte_length(text: &str) -> usize {
    // [8.2.8] MISTAKE E0277: strings cannot be indexed by an integer.
    // WHY: byte 0 may be only part of a character, and finding the n-th
    // character means scanning, so it cannot promise constant time.
    //~ let letter = text[0];
    text.len()
}

/// [8.2.10] Three views of text: bytes, `char`s (Unicode scalar values) and
/// grapheme clusters (what a reader calls letters). Returns the first two.
/// The standard library has no grapheme splitting; that needs a crate.
pub fn bytes_and_chars(text: &str) -> (usize, usize) {
    let mut bytes = 0;
    for _byte in text.bytes() {
        bytes += 1;
    }
    let mut chars = 0;
    for _ch in text.chars() {
        chars += 1;
    }
    (bytes, chars)
}

/// [8.2.10] Hand-written grapheme clusters for "नमस्ते", as the book lists
/// them. Segmentation rules vary by Unicode version, so a crate may differ.
pub const NAMASTE_CLUSTERS: [&str; 4] = ["न", "म", "स्", "ते"];

/// [8.2.11] A range slices by BYTE positions, and both ends must fall on
/// character boundaries or the program PANICS.
pub fn spine_label(title: &str, end_byte: usize) -> &str {
    // RUNTIME MISTAKE: `&"Здравствуйте"[0..1]` compiles for a `&str` value,
    // then panics because byte 1 is inside 'З'. See the integration tests.
    &title[0..end_byte]
}

/// [8.2.12] To take the first `n` characters safely, walk `chars()`.
/// WHY: this can never cut a character in half (it can split a grapheme).
#[allow(clippy::explicit_counter_loop)] // `enumerate` is Chapter 13
pub fn first_chars(title: &str, n: usize) -> String {
    let mut out = String::new();
    let mut taken = 0;
    for ch in title.chars() {
        if taken == n {
            break;
        }
        out.push(ch);
        taken += 1;
    }
    out
}

/// [8.2.13] `contains` searches and `replace` builds a new `String`. WHY use
/// them: they handle UTF-8 boundaries for you.
pub fn retitle(title: &str, old: &str, new: &str) -> Option<String> {
    if title.contains(old) {
        Some(title.replace(old, new))
    } else {
        None
    }
}

/// `pub` on the function too: a public module alone is not enough.
pub fn add_to_waitlist(name: &str) -> usize {
    name_is_valid(name);
    1
}

pub fn seat_at_table(name: &str) -> u32 {
    name.len() as u32 + 1
}

// Private helper: usable only in `hosting` and its children.
fn name_is_valid(name: &str) {
    assert!(!name.is_empty(), "a guest needs a name");
}

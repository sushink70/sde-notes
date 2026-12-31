//! INTEGRATION TEST: its own crate, so it can use only the public API.

use restaurant::{customer, menu::Dish, Breakfast};

#[test]
fn guest_can_eat() {
    let visit = customer::eat_at_restaurant("Meera");
    assert!(visit.contains("Wheat toast with mango"));
    assert!(visit.contains("Bill: Rs 120"));
}

#[test]
fn public_items_are_usable() {
    assert_eq!(Breakfast::summer("Rye").toast, "Rye");
    assert_eq!(Dish::Idli.price(), 50);
}

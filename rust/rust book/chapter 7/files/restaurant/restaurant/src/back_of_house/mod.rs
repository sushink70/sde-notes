//! OLDER FILE STYLE: `back_of_house/mod.rs` works like `back_of_house.rs`.
//! Both are valid, but you can't have both for the same module.

use crate::menu::Dish;

/// A public struct: each field is still private unless marked `pub`.
pub struct Breakfast {
    pub toast: String,
    seasonal_fruit: String,
}

impl Breakfast {
    /// Needed because outside code can't set `seasonal_fruit` itself.
    pub fn summer(toast: &str) -> Breakfast {
        Breakfast {
            toast: toast.to_string(),
            seasonal_fruit: String::from("mango"),
        }
    }

    pub fn describe(&self) -> String {
        format!("{} toast with {}", self.toast, self.seasonal_fruit)
    }
}

/// A public enum: ALL its variants are automatically public.
#[derive(Debug)]
pub enum Appetizer {
    Soup,
    Salad,
}

pub(crate) fn cook_order(dish: Dish) -> String {
    // `pub(crate)`: visible anywhere in this crate, but not outside it.
    let mut ticket = format!("{dish} cooked");
    if matches!(dish, Dish::Coffee) {
        ticket = fix_incorrect_order(dish);
    }
    ticket
}

fn fix_incorrect_order(dish: Dish) -> String {
    // `super::` starts in the parent module (here, the crate root).
    let table = super::front_of_house::hosting::seat_at_table("chef");
    // `self::` starts in the current module.
    self::apologise(table) + &format!(" Remade {dish}.")
}

fn apologise(table: u32) -> String {
    format!("Sorry, table {table}!")
}

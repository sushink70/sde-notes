// Idiom for structs and enums: import the item itself.
use crate::back_of_house;
use crate::menu::Dish;

pub fn pour_water(table: u32) -> String {
    format!("Water poured at table {table}.")
}

pub fn take_order(table: u32, dish: Dish) -> String {
    format!("Table {table}: {}", back_of_house::cook_order(dish))
}

pub fn take_payment(dishes: &[Dish]) -> u32 {
    dishes.iter().map(|d| d.price()).sum()
}

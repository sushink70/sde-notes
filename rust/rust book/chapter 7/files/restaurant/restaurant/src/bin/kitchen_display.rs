//! A SECOND binary crate. Run: cargo run --bin kitchen_display

use restaurant::menu::*; // glob: handy, but hides where names come from

fn main() {
    println!("Now cooking: {}", todays_special());
    println!("Idli is Rs {}", Dish::Idli.price());
}

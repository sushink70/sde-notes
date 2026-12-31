// 7.1: every file in src/bin/ is a separate binary crate.
// Run with: cargo run --bin kitchen
use rust_modules_tutorial::{Appetizer, Breakfast};

fn main() {
    let meal = Breakfast::summer("Sourdough");
    println!("{meal:?} with {:?}", Appetizer::Soup);
}

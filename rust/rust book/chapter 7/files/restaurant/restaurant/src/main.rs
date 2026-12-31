//! BINARY CRATE ROOT (same name as the package). It is a separate crate from
//! the library, so it uses `restaurant::...` and sees only PUBLIC items.

use restaurant::customer::eat_at_restaurant;
use restaurant::menu::{self, Dish};
use restaurant::{hosting, Appetizer};

fn main() -> std::io::Result<()> {
    menu::print_menu()?;
    println!("Special: {}", menu::todays_special());

    // Short path thanks to `pub use` in lib.rs.
    println!("Queue position: {}", hosting::add_to_waitlist("Ravi"));

    println!("{}", eat_at_restaurant("Meera"));

    for starter in [Appetizer::Soup, Appetizer::Salad] {
        println!("Starter: {starter:?}");
    }
    println!("Coffee costs Rs {}", Dish::Coffee.price());
    Ok(())
}

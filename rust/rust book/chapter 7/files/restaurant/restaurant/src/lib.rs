//! LIBRARY CRATE ROOT. Its contents form the root module, named `crate`.
//!
//! Module tree:
//! ```text
//! crate
//!  ├── front_of_house        (private; src/front_of_house.rs)
//!  │    ├── hosting          (src/front_of_house/hosting.rs)
//!  │    └── serving          (src/front_of_house/serving.rs)
//!  ├── back_of_house         (private; src/back_of_house/mod.rs)
//!  ├── menu                  (public;  src/menu.rs)
//!  ├── customer              (public;  inline below)
//!  └── tests                 (only built by `cargo test`)
//! ```
//!
//! PRIVACY: items are private by default. Private items are visible in the
//! module that defines them and in its children. The lines below prove it:
//! each example MUST fail to compile, and `cargo test` checks that.
//!
//! A private module can't be reached from outside:
//! ```compile_fail
//! restaurant::front_of_house::hosting::add_to_waitlist();
//! ```
//! A private struct field can't be read:
//! ```compile_fail
//! let b = restaurant::Breakfast::summer("Rye");
//! println!("{}", b.seasonal_fruit);
//! ```
//! A struct with a private field can't be built with a literal:
//! ```compile_fail
//! let b = restaurant::Breakfast { toast: String::from("Rye") };
//! ```

// `mod name;` DECLARES a module and loads it from another file.
// Declare each file once. It is not an "include".
mod back_of_house;
mod front_of_house;
pub mod menu;

// RE-EXPORTING with `pub use`: the items live in private modules, but
// outside code can use them through these shorter public paths.
pub use crate::back_of_house::{Appetizer, Breakfast};
pub use crate::front_of_house::hosting;

// An INLINE module.
pub mod customer {
    // `use` applies only to the scope it is written in, so a `use` in the
    // crate root would not be visible here.
    use crate::front_of_house::{hosting, serving};
    use crate::menu::Dish;
    use crate::Breakfast;

    pub fn eat_at_restaurant(name: &str) -> String {
        // Idiom for functions: import the PARENT module, so the call
        // site shows that the function is not local.
        let position = hosting::add_to_waitlist(name);
        let table = hosting::seat_at_table(name);

        // ABSOLUTE path (starts at `crate`)...
        let water = crate::front_of_house::serving::pour_water(table);
        // ...and RELATIVE path (`super` is the parent of `customer`).
        let order = super::front_of_house::serving::take_order(table, Dish::Dosa);

        // Public fields can be changed; private ones cannot.
        let mut meal = Breakfast::summer("Rye");
        meal.toast = String::from("Wheat");

        let bill = serving::take_payment(&[Dish::Dosa, Dish::Coffee]);

        format!(
            "{name} was #{position} in line, got table {table}.\n\
             {water}\n{order}\nBreakfast: {}\nBill: Rs {bill}",
            meal.describe()
        )
    }
}

// UNIT TESTS are a child module, so they can see private items.
#[cfg(test)]
mod tests {
    // GLOB import: brings the parent's names into scope.
    use super::*;

    #[test]
    fn child_can_use_parents_private_items() {
        assert_eq!(front_of_house::hosting::seat_at_table("Asha"), 5);
    }
}

//! LIBRARY CRATE ROOT (7.1). This file forms the implicit module `crate`.
//!
//! Module tree:
//! crate
//! ├── front_of_house      (private)
//! │   ├── hosting
//! │   └── serving
//! ├── back_of_house       (private, defined inline below)
//! └── name_clash

// 7.5: `mod x;` loads a module from another file. Declare it once only;
// it is not an "include". This one lives in src/front_of_house.rs
mod front_of_house;

// 7.4: `pub use` RE-EXPORTS. Outsiders can write
// `rust_modules_tutorial::hosting` although `front_of_house` is private.
pub use crate::front_of_house::hosting;

// 7.3: the types named in our public API must be reachable by callers.
pub use crate::back_of_house::{Appetizer, Breakfast};

// 7.2: an inline module. Items are PRIVATE by default.
mod back_of_house {
    // A pub struct still has private fields unless each is marked pub.
    #[derive(Debug)]
    pub struct Breakfast {
        pub toast: String,
        seasonal_fruit: String,
    }

    impl Breakfast {
        // Needed because outside code cannot set `seasonal_fruit`.
        pub fn summer(toast: &str) -> Breakfast {
            Breakfast {
                toast: String::from(toast),
                seasonal_fruit: String::from("peaches"),
            }
        }

        pub fn fruit(&self) -> &str {
            &self.seasonal_fruit
        }
    }

    // In a pub enum, every variant is public automatically.
    #[derive(Debug)]
    pub enum Appetizer {
        Soup,
        Salad,
    }

    pub fn fix_order() -> String {
        cook();
        // 7.3: `super` means the parent module (here, the crate root).
        super::deliver()
    }

    // Private: visible only in `back_of_house` and its children.
    fn cook() {}
}

fn deliver() -> String {
    String::from("order delivered")
}

/// 7.4: names that clash.
pub mod name_clash {
    // Idiom: import the PARENT module for functions...
    use std::fmt;
    // ...but the full item for structs and enums.
    use std::collections::HashMap;
    // `as` gives an imported item a new name.
    use std::io::Result as IoResult;

    pub fn format_item(out: &mut String) -> fmt::Result {
        fmt::Write::write_str(out, "item")
    }

    pub fn io_ok() -> IoResult<()> {
        Ok(())
    }

    pub fn stock() -> HashMap<&'static str, u32> {
        HashMap::from([("bread", 3)])
    }
}

/// The public API. Sibling items in the crate root can see each other.
pub fn eat_at_restaurant() -> Vec<String> {
    let mut log = Vec::new();

    // 7.3: ABSOLUTE path (starts at `crate`)
    log.push(crate::front_of_house::hosting::add_to_waitlist("Asha"));
    // RELATIVE path (starts from the current module)
    log.push(front_of_house::hosting::seat_at_table(4));

    let mut meal = Breakfast::summer("Rye");
    meal.toast = String::from("Wheat");
    log.push(format!("{} toast with {}", meal.toast, meal.fruit()));
    // meal.seasonal_fruit = String::new(); // ERROR E0616: private field

    for a in [Appetizer::Soup, Appetizer::Salad] {
        log.push(format!("appetizer: {a:?}"));
    }

    log.push(back_of_house::fix_order());
    log.push(front_of_house::serving::serve());
    log
}

// A child module, compiled only for `cargo test`.
#[cfg(test)]
mod tests {
    // Glob: brings everything from the parent into scope, private items too.
    use super::*;

    #[test]
    fn full_visit() {
        assert_eq!(eat_at_restaurant().len(), 7);
    }

    #[test]
    fn child_sees_parent_private_items() {
        assert_eq!(deliver(), "order delivered");
    }

    #[test]
    fn clash_examples() {
        let mut s = String::new();
        assert!(name_clash::format_item(&mut s).is_ok());
        assert!(name_clash::io_ok().is_ok());
        assert_eq!(name_clash::stock()["bread"], 3);
    }
}

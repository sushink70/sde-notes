// BINARY CRATE ROOT. It has the same name as the package and uses the
// library like any outside user would: only `pub` items are visible.

// 7.4: external package, plus a nested path.
use rand::Rng;
use std::{collections::HashSet, io::{self, Write}};

use rust_modules_tutorial::{eat_at_restaurant, hosting};

// 7.4: `use` applies only to its own scope.
mod customer {
    // `hosting` from above is NOT in scope here, so import it again.
    use rust_modules_tutorial::hosting;

    pub fn arrive() -> String {
        hosting::add_to_waitlist("Ravi")
    }
}

fn main() -> io::Result<()> {
    let mut out = io::stdout();
    for line in eat_at_restaurant() {
        writeln!(out, "{line}")?;
    }
    writeln!(out, "{}", customer::arrive())?;

    let table = rand::thread_rng().gen_range(1..=10);
    writeln!(out, "{}", hosting::seat_at_table(table))?;

    let unique: HashSet<_> = ["tea", "tea", "coffee"].into_iter().collect();
    writeln!(out, "{} unique drinks", unique.len())?;

    // ERROR E0603: module `front_of_house` is private
    // rust_modules_tutorial::front_of_house::serving::serve();
    Ok(())
}

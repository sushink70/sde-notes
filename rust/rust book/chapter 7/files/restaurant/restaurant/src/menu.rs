// Two types called `Result` would clash. Option 1: import the parent module.
use std::fmt;
// Option 2: rename with `as`.
use std::io::Result as IoResult;
// NESTED paths; `self` here imports `std::io` itself too.
use std::io::{self, Write};

// An EXTERNAL package: the path starts with the crate's name.
use rand::Rng;

#[derive(Debug, Clone, Copy)]
pub enum Dish {
    Dosa,
    Idli,
    Coffee,
}

impl Dish {
    pub fn price(&self) -> u32 {
        // A `use` inside a function is scoped to that function.
        use Dish::*;
        match self {
            Dosa => 90,
            Idli => 50,
            Coffee => 30,
        }
    }
}

impl fmt::Display for Dish {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

pub fn todays_special() -> Dish {
    let all = [Dish::Dosa, Dish::Idli, Dish::Coffee];
    all[rand::thread_rng().gen_range(0..all.len())]
}

pub fn print_menu() -> IoResult<()> {
    let mut out = io::stdout().lock();
    for dish in [Dish::Dosa, Dish::Idli, Dish::Coffee] {
        writeln!(out, "{dish:<8} Rs {}", dish.price())?;
    }
    Ok(())
}

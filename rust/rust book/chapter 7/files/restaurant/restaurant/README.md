# Restaurant: Rust Book, Chapter 7

    cargo run                          # main binary
    cargo run --bin kitchen_display    # second binary
    cargo test                         # unit, integration and privacy tests
    cargo doc --open                   # browse the public API

## Read in this order

| Section | Topic | Files |
|---|---|---|
| 7.1 | Packages, crates, crate roots | Cargo.toml, src/main.rs, src/lib.rs, src/bin/ |
| 7.2 | Modules, scope, privacy | src/lib.rs, src/back_of_house/mod.rs |
| 7.3 | Paths, pub, super, public structs and enums | src/lib.rs, src/back_of_house/mod.rs |
| 7.4 | use, as, pub use, nested paths, glob, external crates | src/menu.rs, src/lib.rs, src/main.rs |
| 7.5 | Modules in separate files | src/front_of_house.rs and its folder |

## Exercises
1. Remove `pub` from `add_to_waitlist` and read the compiler error.
2. Remove `pub use crate::front_of_house::hosting;` and fix main.rs.
3. Add a `billing` module in its own file with a public `add_tax` function.
4. Change `use std::io::Result as IoResult;` to import `Result` directly,
   then also import `std::fmt::Result`. See what clashes.

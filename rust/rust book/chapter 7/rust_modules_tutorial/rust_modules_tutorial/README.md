# Rust Book, chapter 7: packages, crates and modules

## Run
    cargo run                  # main binary
    cargo run --bin kitchen    # second binary
    cargo test
    cargo doc --open

## Reading order
| Section | Topic                        | File |
|---------|------------------------------|------|
| 7.1     | Packages and crates          | Cargo.toml, src/lib.rs, src/bin/kitchen.rs |
| 7.2     | Modules, scope, privacy      | src/lib.rs |
| 7.3     | Paths, pub, super            | src/lib.rs |
| 7.4     | use, as, pub use, glob, rand | src/lib.rs, src/main.rs |
| 7.5     | Modules in separate files    | src/front_of_house* |

## Exercises (break it, read the error, fix it)
1. Remove `pub` from `mod hosting` in src/front_of_house.rs.
2. Uncomment the two ERROR lines.
3. Delete `use rust_modules_tutorial::hosting;` inside `mod customer`.
4. Add a `billing` module in its own file with one public function.

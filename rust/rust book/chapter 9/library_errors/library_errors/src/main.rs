use std::env; // reading arguments is Chapter 12
use std::error::Error;
use std::path::PathBuf;

use library_errors::{panics, recoverable, validation};

// [9.2] `main` may return `Result<(), E>`, which allows `?` here. Exit code is
// 0 for `Ok`, nonzero for `Err`. Read `Box<dyn Error>` as "any kind of error"
// (trait objects: Chapter 18).
fn main() -> Result<(), Box<dyn Error>> {
    let demo = env::args().nth(1).unwrap_or_default();

    // [9.1] Deliberate crashes, only when asked for.
    if demo == "panic" {
        panics::copies_on_shelf(1, 2);
    }
    if demo == "index" {
        panics::title_at(&["Emma", "Dune", "Kim"], 99);
    }

    let dir: PathBuf = env::temp_dir().join("library_errors_demo");
    std::fs::create_dir_all(&dir)?;

    let catalog = dir.join("catalog.txt");
    recoverable::open_or_create_catalog(&catalog);
    println!("Catalog ready at {}", catalog.display());

    // [9.2] The caller decides what a propagated error means: here, a default.
    let name = match recoverable::read_librarian_question(&dir.join("librarian.txt")) {
        Ok(n) => n,
        Err(_) => String::from("the volunteer"),
    };
    println!("On duty: {}", name.trim());

    let shelf = validation::parse_shelf("42")?; // `String` converts into the box
    println!("{}", validation::shelf_label(shelf));
    println!("Catalog server: {}", validation::catalog_server());

    if demo == "fail" {
        // [9.2] `?` in `main`: prints the error and exits with code 1.
        recoverable::read_member_count(&dir.join("no_such_file.txt"))?;
    }

    Ok(())
}

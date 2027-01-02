//! A guided tour: `cargo run`. Section numbers match the library code.

use library_collections::{hash_maps, strings, vectors};
use std::collections::HashMap;

fn main() {
    println!("== 8.1 Vectors ==");
    let mut shelf = vectors::empty_shelf();
    vectors::acquire(&mut shelf, "Dune");
    vectors::acquire(&mut shelf, "Emma");
    println!("Indexed: {}", vectors::title_at(&shelf, 0));
    println!("{}", vectors::describe_slot(&shelf, 100));

    let mut pages = vectors::starting_page_counts();
    let first = vectors::first_then_add(&mut pages, 200);
    vectors::add_appendix(&mut pages, 10);
    println!(
        "First was {first:?}; total {}",
        vectors::total_pages(&pages)
    );
    for cell in &vectors::sample_row() {
        println!("  {}", vectors::describe_cell(cell));
    }
    println!("Lent: {:?}", vectors::lend_last(&mut shelf));
    println!("Temporary display held {}", vectors::temporary_display());

    println!("\n== 8.2 Strings ==");
    let (a, b, c) = strings::new_labels();
    println!("{a} / {b} / {c}");
    for sign in &strings::welcome_signs() {
        let (bytes, chars) = strings::bytes_and_chars(sign);
        println!("{sign}: {bytes} bytes, {chars} chars");
    }
    println!("{}", strings::shelf_code("SF"));
    let author = String::from("Jane Austen");
    let label = strings::join_with_plus(String::from("Emma"), &author);
    println!("{label}");
    println!("{}", strings::catalogue_label(&b, &c, &author));
    println!("len(Hola) = {}", strings::byte_length("Hola"));
    println!("Clusters: {:?}", strings::NAMASTE_CLUSTERS);
    println!("Slice: {}", strings::spine_label("Здравствуйте", 4));
    println!("Chars: {}", strings::first_chars("Здравствуйте", 3));
    for b in "Зд".bytes() {
        print!("{b} ");
    }
    println!();
    println!("{:?}", strings::retitle("Old Atlas", "Old", "New"));

    println!("\n== 8.3 Hash maps ==");
    let mut stock = hash_maps::opening_stock();
    hash_maps::set_copies(&mut stock, "Dune", 5);
    hash_maps::ensure_listed(&mut stock, "Emma");
    hash_maps::ensure_listed(&mut stock, "Ulysses");
    hash_maps::add_copies(&mut stock, "Emma", 2);
    println!("{:?}", hash_maps::stock_report(&stock));
    println!(
        "Copies of Beloved: {}",
        hash_maps::copies_of(&stock, "Beloved")
    );

    let mut loans = HashMap::new();
    hash_maps::register_loan(&mut loans, String::from("Asha"), 14);
    println!("Loans: {loans:?}");
    println!("{:?}", hash_maps::borrowed_index("Emma", "Austen"));
    println!("{:?}", hash_maps::count_searches("dune emma dune"));
    println!("{:?}", hash_maps::fixed_hasher_map());
}

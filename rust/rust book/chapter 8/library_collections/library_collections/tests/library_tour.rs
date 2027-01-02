//! Integration tests. Testing is taught in Chapter 11; here you only need to
//! know that `#[test]` marks a test and `#[should_panic]` expects a panic.

use library_collections::{hash_maps, strings, vectors};
use std::collections::HashMap;

#[test]
fn vectors_grow_read_and_shrink() {
    let mut shelf = vectors::empty_shelf();
    assert!(shelf.is_empty());
    vectors::acquire(&mut shelf, "Dune");
    assert_eq!(vectors::title_at(&shelf, 0), "Dune");
    assert_eq!(vectors::describe_slot(&shelf, 0), "Slot 0: Dune");
    assert_eq!(
        vectors::describe_slot(&shelf, 9),
        "No slot 9; the shelf has 1 books"
    );
    assert_eq!(vectors::lend_last(&mut shelf), Some(String::from("Dune")));
    assert_eq!(vectors::lend_last(&mut shelf), None);
    assert_eq!(vectors::temporary_display(), 2);
}

#[test]
fn vectors_iterate_and_mix_kinds() {
    let mut pages = vectors::starting_page_counts();
    assert_eq!(vectors::first_then_add(&mut pages, 3), Some(100));
    vectors::add_appendix(&mut pages, 1);
    assert_eq!(pages, vec![101, 321, 58, 4]);
    assert_eq!(vectors::total_pages(&pages), 484);
    let row = vectors::sample_row();
    assert_eq!(vectors::describe_cell(&row[0]), "title Emma");
    assert_eq!(vectors::describe_cell(&row[1]), "474 pages");
    assert_eq!(vectors::describe_cell(&row[2]), "price 10.12");
}

// [8.1.4] Out-of-bounds indexing compiles, then panics.
#[test]
#[should_panic(expected = "index out of bounds")]
fn indexing_past_the_end_panics() {
    let shelf = vectors::empty_shelf();
    vectors::title_at(&shelf, 100);
}

#[test]
fn strings_are_created_and_combined() {
    let (a, b, c) = strings::new_labels();
    assert_eq!(
        (a.as_str(), b.as_str(), c.as_str()),
        ("New arrivals", "Fiction", "History")
    );
    assert_eq!(strings::shelf_code("SF"), "SF-A1");
    let author = String::from("Austen");
    let label = strings::join_with_plus(String::from("Emma"), &author);
    assert_eq!(label, "Emma by Austen");
    assert_eq!(
        strings::catalogue_label(&b, &c, &author),
        "Fiction-History-Austen"
    );
}

#[test]
fn strings_are_utf8() {
    assert_eq!(strings::welcome_signs().len(), 6);
    assert_eq!(strings::byte_length("Hola"), 4);
    assert_eq!(strings::byte_length("Здравствуйте"), 24);
    assert_eq!(strings::bytes_and_chars("नमस्ते"), (18, 6));
    assert_eq!(strings::NAMASTE_CLUSTERS.concat(), "नमस्ते");
    assert_eq!(strings::spine_label("Здравствуйте", 4), "Зд");
    assert_eq!(strings::first_chars("Здравствуйте", 3), "Здр");
    assert_eq!(strings::first_chars("Hi", 10), "Hi");
    assert_eq!(
        strings::retitle("Old Atlas", "Old", "New"),
        Some(String::from("New Atlas"))
    );
    assert_eq!(strings::retitle("Atlas", "Old", "New"), None);
}

// [8.2.11] Slicing inside a character compiles, then panics.
#[test]
#[should_panic(expected = "char boundary")]
fn slicing_inside_a_character_panics() {
    strings::spine_label("Здравствуйте", 1);
}

#[test]
fn hash_maps_insert_and_update() {
    let mut stock = hash_maps::opening_stock();
    assert_eq!(hash_maps::copies_of(&stock, "Dune"), 3);
    assert_eq!(hash_maps::copies_of(&stock, "Beloved"), 0);
    hash_maps::set_copies(&mut stock, "Dune", 5);
    hash_maps::ensure_listed(&mut stock, "Dune");
    hash_maps::ensure_listed(&mut stock, "Ulysses");
    hash_maps::add_copies(&mut stock, "Emma", 2);
    assert_eq!(
        hash_maps::stock_report(&stock),
        vec!["Dune: 5", "Emma: 5", "Ulysses: 1"]
    );
}

#[test]
fn hash_maps_own_borrow_count_and_hash() {
    let mut loans = HashMap::new();
    hash_maps::register_loan(&mut loans, String::from("Asha"), 14);
    assert_eq!(loans.get("Asha"), Some(&14));
    let index = hash_maps::borrowed_index("Emma", "Austen");
    assert_eq!(index.get("Emma"), Some(&"Austen"));
    let counts = hash_maps::count_searches("dune emma  dune");
    assert_eq!(counts.get("dune"), Some(&2));
    assert_eq!(counts.get("emma"), Some(&1));
    assert_eq!(hash_maps::fixed_hasher_map().get("Dune"), Some(&3));
}

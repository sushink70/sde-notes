//! Integration tests (chapter 11). They use only the library's public items.
use bistro_ownership::{borrowing, ownership, slices};

#[test]
fn move_keeps_the_same_heap_buffer() {
    // 4.1: a move copies pointer, length and capacity, not the text.
    let order = String::from("dosa");
    let address = order.as_ptr();
    let moved = ownership::hand_over_order(order);
    assert_eq!(moved.as_ptr(), address);
}

#[test]
fn clone_makes_a_second_buffer() {
    let (a, b) = ownership::duplicate_order("dosa");
    assert_eq!(a, b);
    assert_ne!(a.as_ptr(), b.as_ptr());
}

#[test]
fn ownership_basics() {
    assert_eq!(ownership::count_plates(), 12);
    assert_eq!(ownership::write_order("chai"), "masala dosa, chai");
    assert_eq!(ownership::scope_demo(), 5);
    assert_eq!(
        ownership::copy_table_info(),
        (7, true, 420.5, 'B', (7, 'B'))
    );
    assert_eq!(ownership::service_round(), (10, 4));
    let dish = ownership::garnish(ownership::plate_up());
    let (dish, length) = ownership::measure_and_return(dish);
    assert_eq!(dish, "vada with coriander");
    assert_eq!(length, dish.len());
}

#[test]
fn borrowing_rules() {
    let mut order = String::from("thali");
    assert_eq!(borrowing::menu_length(&order), 5);
    borrowing::add_item(&mut order, "lassi");
    assert_eq!(order, "thali, lassi");

    let mut guests = 1;
    borrowing::seat_one_more(&mut guests);
    assert_eq!(guests, 2);

    assert_eq!(borrowing::two_waiters_take_turns(), "table 4, poha, chai");
    assert_eq!(
        borrowing::read_then_edit(),
        (16, String::from("specials: biryani"))
    );
    assert_eq!(borrowing::no_dangle(), "rasam");
}

#[test]
fn words_and_ranges() {
    let order = String::from("curd rice please");
    assert_eq!(slices::first_word(&order), "curd"); // &String
    assert_eq!(slices::first_word(&order[5..]), "rice"); // slice
    assert_eq!(slices::first_word("idli"), "idli"); // literal
    assert_eq!(slices::first_word(""), "");
    assert_eq!(slices::second_word(&order), "rice");
    assert_eq!(slices::second_word("idli"), "");
    assert_eq!(slices::range_forms("samosa"), ("sam", "osa", "samosa"));
    assert_eq!(slices::house_motto(), "Eat well");
}

#[test]
fn a_slice_points_into_the_original() {
    let order = String::from("curd rice");
    let rice = &order[5..9];
    assert_eq!(rice.len(), 4);
    assert_eq!(rice.as_ptr(), order.as_bytes()[5..].as_ptr());
}

#[test]
fn stale_index_and_the_fix() {
    assert_eq!(slices::stale_index_demo(), (6, 0));
    assert_eq!(slices::slice_protects_order(), "lemon");
}

#[test]
fn array_slices() {
    let prices = [80, 120, 40, 60];
    assert_eq!(&prices[1..3], &[120, 40]);
    assert_eq!(slices::total(&prices[1..3]), 160);
    assert_eq!(slices::total(&prices), 300);
}

#[test]
#[should_panic]
fn slicing_inside_a_character_panics() {
    slices::cut_label("Crème", 3);
}

#[test]
#[should_panic]
fn slicing_past_the_end_panics() {
    slices::cut_label("tea", 10);
}

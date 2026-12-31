//! A short dinner service that runs the examples.
use bistro_ownership::{borrowing, ownership, slices};

fn main() {
    println!("== 4.1 Ownership ==");
    println!("plates on the stack: {}", ownership::count_plates());
    println!("order: {}", ownership::write_order("filter coffee"));
    println!("special name length: {}", ownership::scope_demo());

    println!("drop order:");
    ownership::drop_order();

    let order = String::from("two idlis");
    let order = ownership::hand_over_order(order); // move in, move back
    let (first, second) = ownership::duplicate_order(&order);
    println!("original: {first}, clone: {second}");
    println!("copied: {:?}", ownership::copy_table_info());
    println!("service round: {:?}", ownership::service_round());

    let dish = ownership::garnish(ownership::plate_up());
    let (dish, length) = ownership::measure_and_return(dish);
    println!("{dish} ({length} bytes)");

    println!("\n== 4.2 Borrowing ==");
    let mut menu = String::from("thali");
    println!("menu length: {}", borrowing::menu_length(&menu));
    borrowing::add_item(&mut menu, "lassi");
    println!("menu: {menu}");
    let mut guests = 3;
    borrowing::seat_one_more(&mut guests);
    println!("guests: {guests}");
    println!("{}", borrowing::two_waiters_take_turns());
    println!("{:?}", borrowing::read_then_edit());
    println!("soup: {}", borrowing::no_dangle());

    println!("\n== 4.3 Slices ==");
    println!("index vs. length: {:?}", slices::stale_index_demo());
    println!("first word: {}", slices::first_word("ghee roast"));
    println!("second word: {}", slices::second_word("curd rice"));
    println!("ranges: {:?}", slices::range_forms("samosa"));
    println!("motto: {}", slices::house_motto());
    println!("label: {}", slices::cut_label("Crème", 2));
    let prices: [u32; 4] = [80, 120, 40, 60];
    println!("middle two cost: {}", slices::total(&prices[1..3]));
    println!("saved word: {}", slices::slice_protects_order());
}

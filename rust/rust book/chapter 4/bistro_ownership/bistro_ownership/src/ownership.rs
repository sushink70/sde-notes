//! Section 4.1: What Is Ownership?
//!
//! 4.1 Memory management: some languages use a garbage collector, others make
//! you free memory by hand. Rust uses ownership rules checked at compile time.
//!
//! 4.1 The three rules:
//!   1. Each value has an owner.
//!   2. There is only one owner at a time.
//!   3. When the owner goes out of scope, the value is dropped.

/// 4.1 Stack: fixed-size values, last in, first out, like a pile of plates.
/// WHY it is fast: the next free spot is always on top, so nothing is searched.
/// The array's size is part of its type, so it can live on the stack.
/// Calling a function pushes its locals; returning pops them.
pub fn count_plates() -> u32 {
    let pile: [u32; 3] = [4, 6, 2];
    pile[0] + pile[1] + pile[2]
}

/// 4.1 Heap: for data whose size is unknown or can change. The allocator finds
/// room (like a host finding a table) and gives back a pointer.
/// WHY it is slower: allocating takes bookkeeping, and reading follows a pointer.
/// 4.1 Ownership exists mainly to manage this heap data.
///
/// 4.1 `String::from` requests heap memory; `::` means "`from` of `String`".
/// `mut` plus `push_str` works because a `String` can grow. A literal cannot:
/// its bytes are fixed inside the compiled program.
pub fn write_order(extra: &str) -> String {
    let mut order = String::from("masala dosa");
    order.push_str(", ");
    order.push_str(extra);

    // MISTAKE E0599: a literal is a `&str`, which has no `push_str`.
    //- let special = "soup";
    //- special.push_str(" of the day");

    order // ownership moves to the caller (see `plate_up` below)
}

/// 4.1 Scope: a variable is valid from its declaration to the closing brace.
pub fn scope_demo() -> usize {
    let length;
    {
        let special = String::from("rasam"); // valid from here
        length = special.len();
    } // `special` is dropped here: its heap memory is returned (rule 3)

    // MISTAKE E0425: `special` does not exist outside its block.
    //- println!("{special}");

    length
}

/// A receipt that announces when it is dropped.
/// LATER CHAPTERS: struct (5), trait and `impl` (10), `Drop` (15). Needed here
/// only to make the invisible `drop` call visible.
// MISTAKE E0184: a type with `Drop` cannot also be `Copy`. WHY: copies would
// each run the clean-up for what is meant to be one value.
//- #[derive(Clone, Copy)]
pub struct Ticket(pub u32);

impl Drop for Ticket {
    fn drop(&mut self) {
        println!("    drop: ticket #{}", self.0);
    }
}

/// 4.1 `drop` runs automatically. This pattern is called RAII.
/// 4.1 Scope and assignment: assigning a new value drops the old one at once,
/// WHY: nothing can reach the old value any more.
/// Run `cargo run` to see the order: #1, "still open", #3, #2.
pub fn drop_order() {
    let mut _current = Ticket(1);
    _current = Ticket(2); // #1 is dropped on this line
    println!("    still open");
    {
        let _short_lived = Ticket(3);
    } // #3 is dropped here
} // #2 is dropped here

/// 4.1 Move: a `String` is (pointer, length, capacity) on the stack plus text
/// on the heap. `let b = a;` copies those three fields, not the text, and then
/// invalidates `a`.
/// WHY: if both stayed valid, both would free the same memory (a double free).
// Two bindings on purpose, to show two moves in a row.
#[allow(clippy::let_and_return)]
pub fn hand_over_order(order: String) -> String {
    let waiter = order;
    let chef = waiter; // `waiter` is no longer valid

    // MISTAKE E0382: borrow of a moved value.
    //- println!("{waiter}");

    chef
}

/// 4.1 Clone: an explicit deep copy of the heap data.
/// WHY explicit: it can be expensive, and Rust never deep-copies by itself.
pub fn duplicate_order(order: &str) -> (String, String) {
    let original = String::from(order);
    let copy = original.clone();
    (original, copy) // both are valid
}

/// 4.1 Stack-only data is `Copy`: integers, `bool`, floats, `char`, and tuples
/// made only of `Copy` types.
/// WHY no move: copying is cheap and there is no heap memory to free twice.
pub fn copy_table_info() -> (u32, bool, f64, char, (u32, char)) {
    let table = 7_u32;
    let occupied = true;
    let bill = 420.5_f64;
    let section = 'B';
    let seat = (table, section);

    let table2 = table;
    let occupied2 = occupied;
    let bill2 = bill;
    let section2 = section;
    let seat2 = seat;

    // Every original is still usable after the assignment.
    assert!(table == table2 && occupied == occupied2 && bill == bill2);
    assert!(section == section2 && seat == seat2);

    // MISTAKE E0382: a tuple containing a `String` is not `Copy`.
    //- let pair = (1, String::from("idli"));
    //- let moved = pair;
    //- println!("{} {}", pair.1, moved.1);

    (table, occupied, bill, section, seat)
}

/// 4.1 Ownership and functions: passing a `String` moves it, exactly like
/// assignment. It is dropped when this function ends.
pub fn serve(dish: String) -> usize {
    dish.len()
}

/// 4.1 Passing a `u32` copies it, so the caller keeps its own.
pub fn call_table(number: u32) -> u32 {
    number
}

/// 4.1 Return values transfer ownership to the caller.
pub fn plate_up() -> String {
    String::from("vada")
}

/// 4.1 Takes ownership and gives it back.
pub fn garnish(mut dish: String) -> String {
    dish.push_str(" with coriander");
    dish
}

/// 4.1 Returning a tuple hands the `String` back along with a result.
/// WHY this is clumsy: references (4.2) remove the need for it.
pub fn measure_and_return(dish: String) -> (String, usize) {
    let length = dish.len();
    (dish, length)
}

/// Shows moves and copies at a call site.
pub fn service_round() -> (u32, usize) {
    let dish = String::from("upma");
    let table = 5;

    let length = serve(dish); // `dish` moves in
    let called = call_table(table); // `table` is copied

    // MISTAKE E0382: `dish` was moved into `serve`.
    //- println!("{dish}");

    (table + called, length) // `table` is still valid
}

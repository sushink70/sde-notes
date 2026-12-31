//! A short tour of the desk. Run with `cargo run`.

use library_desk::absence::{floor_of, option_samples, shelf_of};
use library_desk::concise::{
    announce_with_if_let, announce_with_match, count_non_dvds, spine_label, spine_label_early,
    spine_label_nested,
};
use library_desk::defining::{
    CatalogueCard, Condition, DamageReport, DeskRequest, Event, IpAddr, Item, MediaKind, ShelfMark,
    new_book, shelving_area,
};
use library_desk::matching::{
    can_enter, damage_fee_cents, describe, is_dvd, loan_days, raffle, renew, stamp_if_first_visit,
};

fn main() {
    println!("== 6.1 Defining enums ==");
    let card = CatalogueCard {
        kind: MediaKind::Book,
        title: String::from("Emma"),
    };
    println!("{} goes to the {}", card.title, shelving_area(card.kind));
    println!("DVDs go to the {}", shelving_area(MediaKind::Dvd));

    let book = new_book("Frankenstein");
    let film = Item::Dvd(String::from("Metropolis"));

    let marks = [
        ShelfMark::Dewey(823, 7),
        ShelfMark::Archive(String::from("Box A")),
    ];
    println!("Shelf marks: {marks:?}"); // arrays: chapter 3

    let events = [
        Event::Borrowed(MediaKind::Dvd),
        Event::Returned(Condition::Good),
    ];
    println!("Events: {events:?}");

    let terminals = [IpAddr::V4(127, 0, 0, 1), IpAddr::V6(String::from("::1"))];
    println!("Catalogue terminals: {terminals:?}");

    let requests = [
        DeskRequest::Close,
        DeskRequest::Move { aisle: 2, bay: 5 },
        DeskRequest::Note(String::from("Quiet please")),
        DeskRequest::SetDueDate(2027, 1, 21),
    ];
    for request in &requests {
        // `for` loop: chapter 3
        println!("{}", request.handle());
    }

    println!("== 6.1 Option ==");
    println!("Emma is on shelf {:?}", shelf_of("Emma"));
    println!("Dracula is on floor {}", floor_of("Dracula"));
    println!("Samples: {:?}", option_samples());

    println!("== 6.2 match ==");
    println!("{}", describe(&book));
    println!("Book loan: {} days", loan_days(MediaKind::Book));
    println!("DVD loan: {} days", loan_days(MediaKind::Dvd));
    let torn = Condition::Damaged(DamageReport { pages_torn: 3 });
    println!("Fee: {} cents", damage_fee_cents(&torn));
    println!("Renewals: {:?}, {:?}", renew(Some(1)), renew(None));
    println!("Raffle: {:?} {:?} {:?}", raffle(3), raffle(7), raffle(9));
    println!("Card 0: {}, card 4: {}", can_enter(0), can_enter(4));
    let mut stamps = 0;
    stamp_if_first_visit(1, &mut stamps);
    stamp_if_first_visit(2, &mut stamps);
    println!("Stamps: {stamps}, is DVD: {}", is_dvd(MediaKind::Book));

    println!("== 6.3 if let and let...else ==");
    println!("{}", announce_with_match(Some(3)));
    println!("{}", announce_with_if_let(Some(3)));
    let mut non_dvds = 0;
    for item in [&book, &film] {
        if let Some(note) = count_non_dvds(item, &mut non_dvds) {
            println!("{note}");
        }
    }
    println!("Non-DVDs seen: {non_dvds}");
    for label in [
        spine_label_nested(&book),
        spine_label_early(&book),
        spine_label(&book),
        spine_label(&film),
    ] {
        println!("{label:?}");
    }
}

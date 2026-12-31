//! LATER CHAPTER (11): integration tests, `#[test]` and `assert_eq!`.

use library_desk::absence::*;
use library_desk::concise::*;
use library_desk::defining::*;
use library_desk::matching::*;

#[test]
fn variants_share_one_type() {
    assert_eq!(shelving_area(MediaKind::Book), "stacks");
    assert_eq!(shelving_area(MediaKind::Dvd), "media corner");
}

#[test]
fn variants_carry_data() {
    assert_eq!(new_book("Emma"), Item::Book(String::from("Emma")));
    assert_ne!(
        ShelfMark::Dewey(823, 7),
        ShelfMark::Archive(String::from("823.7"))
    );
}

#[test]
fn our_ip_addr_differs_from_std() {
    let ours = IpAddr::V4(127, 0, 0, 1);
    // A full path reaches the standard type without importing its name.
    let standard: std::net::IpAddr = std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST);
    assert_eq!(ours, IpAddr::V4(127, 0, 0, 1));
    assert!(standard.is_loopback());
}

#[test]
fn methods_handle_every_request() {
    assert_eq!(DeskRequest::Close.handle(), "Desk closed");
    assert_eq!(
        DeskRequest::Move { aisle: 1, bay: 2 }.handle(),
        "Go to aisle 1, bay 2"
    );
    assert_eq!(DeskRequest::Note(String::from("hi")).handle(), "Note: hi");
    assert_eq!(
        DeskRequest::SetDueDate(2027, 1, 5).handle(),
        "Due 2027-01-05"
    );
}

#[test]
fn option_means_maybe() {
    assert_eq!(shelf_of("Emma"), Some(3));
    assert_eq!(shelf_of("Unknown"), None);
    assert_eq!(floor_of("Dracula"), 1);
    assert_eq!(floor_of("Unknown"), 0);
    assert_eq!(option_samples(), (Some(5), Some('e'), None));
}

#[test]
#[should_panic]
fn unwrap_on_none_panics() {
    risky_shelf("Unknown");
}

#[test]
fn match_returns_values_and_binds_data() {
    assert_eq!(loan_days(MediaKind::Book), 21);
    assert_eq!(loan_days(MediaKind::Dvd), 7);
    assert_eq!(describe(&Item::Dvd(String::from("Up"))), "DVD: Up");
    assert_eq!(damage_fee_cents(&Condition::Good), 0);
    let torn = Condition::Damaged(DamageReport { pages_torn: 2 });
    assert_eq!(damage_fee_cents(&torn), 100);
    assert_eq!(renew(Some(0)), Some(1));
    assert_eq!(renew(None), None);
}

#[test]
fn catch_all_patterns() {
    assert_eq!(raffle(3), Prize::Bookmark);
    assert_eq!(raffle(7), Prize::ToteBag);
    assert_eq!(raffle(9), Prize::Points(9));
    assert_eq!(can_enter(0), "staff");
    assert_eq!(can_enter(8), "public");
    let mut stamps = 0;
    stamp_if_first_visit(1, &mut stamps);
    stamp_if_first_visit(2, &mut stamps);
    assert_eq!(stamps, 1);
    assert!(is_dvd(MediaKind::Dvd));
    assert!(!is_dvd(MediaKind::Book));
}

#[test]
fn concise_forms_agree() {
    assert_eq!(announce_with_match(Some(2)), announce_with_if_let(Some(2)));
    assert_eq!(announce_with_match(None), announce_with_if_let(None));

    let book = Item::Book(String::from("Emma"));
    let film = Item::Dvd(String::from("Up"));
    for item in [&book, &film] {
        assert_eq!(spine_label(item), spine_label_nested(item));
        assert_eq!(spine_label(item), spine_label_early(item));
    }

    let mut count = 0;
    assert_eq!(count_non_dvds(&book, &mut count), None);
    assert!(count_non_dvds(&film, &mut count).is_some());
    assert_eq!(count, 1);
}

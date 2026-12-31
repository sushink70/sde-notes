// `self` starts a relative path at the current module.
use self::helpers::plate;

pub fn serve() -> String {
    plate("pancakes")
}

mod helpers {
    // Extra beyond chapter 7: visible anywhere in this crate, not outside it.
    pub(crate) fn plate(dish: &str) -> String {
        format!("served {dish}")
    }
}

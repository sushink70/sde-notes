//! Because this module was declared as `mod front_of_house;` in lib.rs,
//! its children live in the `front_of_house/` directory.

// `pub mod` makes the module nameable by code that can see `front_of_house`.
// It does NOT make the module's contents public.
pub mod hosting;
pub mod serving;

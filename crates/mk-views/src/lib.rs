//! MoneyKeep's views (ui-slint.md revision 2).
#![allow(clippy::float_arithmetic)]

pub mod sl {
    #![allow(
        clippy::all,
        clippy::pedantic,
        clippy::restriction,
        clippy::nursery,
        missing_debug_implementations,
        unused_qualifications
    )]
    slint::include_modules!();
}

mod convert;
mod window;

#[cfg(feature = "testing")]
pub mod testing;

pub use window::Views;

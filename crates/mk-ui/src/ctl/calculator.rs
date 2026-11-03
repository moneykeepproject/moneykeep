//! The floating calculator (app-desktop.md revision 25). Its window state.

use super::App;

impl App {
    /// Whether the calculator window is open.
    pub(crate) fn calc_open(&self) -> bool {
        self.calc.open
    }

    /// Open or close the calculator.
    pub(crate) fn toggle_calculator(&mut self) {
        self.calc.open = !self.calc.open;
    }
}

/// The calculator's state.
#[derive(Debug, Default)]
pub(crate) struct CalcState {
    pub open: bool,
}

impl CalcState {
    pub(crate) fn from_config(c: &crate::CalculatorConfig) -> Self {
        CalcState {
            open: c.pinned && c.open,
        }
    }
}

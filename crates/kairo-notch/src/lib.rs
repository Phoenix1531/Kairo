//! The Notch (docs/PLAN.md §4): the work behind its tools, without the UI.

#[cfg(feature = "tools")]
pub mod convert;
pub mod notes;
pub mod pomodoro;
#[cfg(feature = "tools")]
pub mod speed;
pub mod system;

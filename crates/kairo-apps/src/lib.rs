//! The Unified App Manager's model (docs/PLAN.md §4): every app however it
//! was installed (apt, snap, Flatpak, AppImage, `/opt`), its true size
//! including the data it keeps in the home folder, and data left behind by
//! apps that are gone.
//!
//! Kairo never runs a package manager: removing a package needs
//! administrator rights and the package manager's own dependency checks, so
//! the scan offers the exact command instead. Files in the home folder can
//! be moved to the Trash, which is recoverable.

pub mod cache;
pub mod desktop;
pub mod dpkg;
pub mod flatpak;
pub mod model;
pub mod names;
pub mod proc;
pub mod scan;
pub mod size;
pub mod snap;
pub mod tools;

pub use model::*;
pub use scan::{Env, scan};

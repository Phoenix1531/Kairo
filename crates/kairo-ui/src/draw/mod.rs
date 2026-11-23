//! Draw on Screen (docs/PLAN.md §4): annotate over the live screen — a
//! meeting, a video, a demo — then keep working, copy or save.
//!
//! The shortcut opens the overlay; pressing it again while the overlay is
//! open switches between drawing and using the apps below.

mod canvas;
mod overlay;

pub fn start(app: &adw::Application) {
    match overlay::current() {
        Some(session) => session.toggle_using_apps(),
        None => overlay::present(app),
    }
}

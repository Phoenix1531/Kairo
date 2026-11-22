//! Stand-in window for utilities not built yet, so the trigger path
//! (shortcut → CLI → daemon → UI) can be exercised end to end in M0.

use adw::prelude::*;
use gtk::{gdk, glib};
use kairo_core::UtilityId;

fn milestone(id: UtilityId) -> &'static str {
    match id {
        UtilityId::ColorPicker => "M1",
        UtilityId::EmojiPicker => "M2",
        UtilityId::Clipboard => "M3",
        UtilityId::TextExtractor => "M4",
    }
}

pub fn present(app: &adw::Application, id: UtilityId) {
    let status = adw::StatusPage::builder()
        .title(id.display_name())
        .description(format!(
            "{}\n\nArrives in milestone {}. Press Esc to close.",
            id.description(),
            milestone(id)
        ))
        .build();

    let view = adw::ToolbarView::new();
    view.add_top_bar(&adw::HeaderBar::new());
    view.set_content(Some(&status));

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title(id.display_name())
        .default_width(480)
        .default_height(360)
        .content(&view)
        .build();

    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(glib::clone!(
        #[weak]
        window,
        #[upgrade_or]
        glib::Propagation::Proceed,
        move |_, key, _, _| {
            if key == gdk::Key::Escape {
                window.close();
                glib::Propagation::Stop
            } else {
                glib::Propagation::Proceed
            }
        }
    ));
    window.add_controller(keys);
    window.present();
}

//! The optional review window: the extracted text, editable, with a copy
//! button (Settings → Text Extractor → Show result window).

use adw::prelude::*;

pub fn present(app: &adw::Application, text: &str) {
    let buffer = gtk::TextBuffer::builder().text(text).build();
    let view = gtk::TextView::builder()
        .buffer(&buffer)
        .wrap_mode(gtk::WrapMode::WordChar)
        .top_margin(12)
        .bottom_margin(12)
        .left_margin(14)
        .right_margin(14)
        .css_classes(["ocr-result"])
        .build();
    let scroller = gtk::ScrolledWindow::builder()
        .child(&view)
        .vexpand(true)
        .build();

    let copy = gtk::Button::builder()
        .label("Copy")
        .css_classes(["suggested-action"])
        .build();
    let header = adw::HeaderBar::new();
    header.pack_end(&copy);

    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(&scroller));
    let content = adw::ToolbarView::new();
    content.add_top_bar(&header);
    content.set_content(Some(&toasts));

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Extracted Text")
        .default_width(560)
        .default_height(380)
        .content(&content)
        .build();
    copy.connect_clicked(move |button| {
        let text = buffer.text(&buffer.start_iter(), &buffer.end_iter(), false);
        button.clipboard().set_text(&text);
        toasts.add_toast(adw::Toast::new("Copied"));
    });
    window.present();
}

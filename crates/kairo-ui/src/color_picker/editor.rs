//! Color editor: the picked color in every format, contrast, and history.

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::glib;
use kairo_color::{Format, Rgb};
use kairo_config::{ColorHistory, Config};

use super::overlay::{draw_swatch, rounded_rect, unit};
use crate::widgets;

const WINDOW_NAME: &str = "kairo-color-editor";
const WHITE: Rgb = Rgb::new(255, 255, 255);
const BLACK: Rgb = Rgb::new(0, 0, 0);

struct Editor {
    color: Cell<Rgb>,
    hero: gtk::DrawingArea,
    hero_label: gtk::Label,
    format_rows: Vec<(Format, adw::ActionRow)>,
    contrast_rows: [(Rgb, adw::ActionRow); 2],
    history: gtk::FlowBox,
    toasts: adw::ToastOverlay,
}

/// Opens the editor showing `color`, reusing an open editor window.
pub fn present(app: &adw::Application, color: Rgb) {
    if let Some(window) = app
        .windows()
        .into_iter()
        .find(|w| w.widget_name() == WINDOW_NAME)
    {
        window.close();
    }

    let toasts = adw::ToastOverlay::new();
    let (scroller, body) = widgets::page_body(560);
    body.set_margin_top(12);

    let hero = gtk::DrawingArea::builder()
        .content_height(132)
        .hexpand(true)
        .build();
    let hero_label = gtk::Label::builder().css_classes(["editor-hex"]).build();
    let hero_box = gtk::Overlay::builder().child(&hero).build();
    hero_box.add_overlay(&hero_label);
    body.append(&hero_box);

    let copy_format = Config::load().unwrap_or_default().color_picker.copy_format;
    let formats = adw::PreferencesGroup::builder().title("Formats").build();
    let format_rows: Vec<(Format, adw::ActionRow)> = Format::ALL
        .into_iter()
        .map(|format| {
            let row = adw::ActionRow::builder()
                .title(format.label())
                .use_markup(false)
                .subtitle_selectable(true)
                .css_classes(["property"])
                .build();
            if format == copy_format {
                row.add_suffix(
                    &gtk::Label::builder()
                        .label("Copied")
                        .valign(gtk::Align::Center)
                        .css_classes(["planned-pill"])
                        .build(),
                );
            }
            formats.add(&row);
            (format, row)
        })
        .collect();
    body.append(&formats);

    let contrast = adw::PreferencesGroup::builder()
        .title("Contrast")
        .description("WCAG 2 contrast ratio of this color against plain backgrounds.")
        .build();
    let contrast_rows = [WHITE, BLACK].map(|bg| {
        let row = adw::ActionRow::builder()
            .title(if bg == WHITE { "On white" } else { "On black" })
            .build();
        contrast.add(&row);
        (bg, row)
    });
    body.append(&contrast);

    let history_group = adw::PreferencesGroup::builder().title("History").build();
    let clear = gtk::Button::builder()
        .label("Clear")
        .valign(gtk::Align::Center)
        .css_classes(["flat"])
        .build();
    history_group.set_header_suffix(Some(&clear));
    let history = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .max_children_per_line(12)
        .min_children_per_line(4)
        .column_spacing(8)
        .row_spacing(8)
        .css_classes(["history-swatches"])
        .build();
    history_group.add(&history);
    body.append(&history_group);
    toasts.set_child(Some(&scroller));

    let editor = Rc::new(Editor {
        color: Cell::new(color),
        hero: hero.clone(),
        hero_label,
        format_rows,
        contrast_rows,
        history,
        toasts: toasts.clone(),
    });

    let e = Rc::downgrade(&editor);
    hero.set_draw_func(move |_, cr, w, h| {
        if let Some(e) = e.upgrade() {
            rounded_rect(cr, 0.0, 0.0, f64::from(w), f64::from(h), 16.0);
            let c = e.color.get();
            cr.set_source_rgb(unit(c.r), unit(c.g), unit(c.b));
            let _ = cr.fill();
        }
    });

    for (format, row) in &editor.format_rows {
        let copy = copy_button();
        let (e, format) = (Rc::downgrade(&editor), *format);
        copy.connect_clicked(move |button| {
            if let Some(e) = e.upgrade() {
                button.clipboard().set_text(&format.format(e.color.get()));
                e.toasts
                    .add_toast(adw::Toast::new(&format!("Copied {}", format.label())));
            }
        });
        row.add_suffix(&copy);
    }

    let e = Rc::downgrade(&editor);
    clear.connect_clicked(move |_| {
        let _ = ColorHistory::default().save();
        if let Some(e) = e.upgrade() {
            e.rebuild_history();
        }
    });

    let pick_again = gtk::Button::builder()
        .child(&widgets::icon("kairo-color-picker", 18))
        .tooltip_text("Pick another color")
        .build();
    let header = adw::HeaderBar::new();
    header.pack_start(&pick_again);
    let view = adw::ToolbarView::new();
    view.add_top_bar(&header);
    view.set_content(Some(&toasts));

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Color Picker")
        .default_width(460)
        .default_height(720)
        .content(&view)
        .build();
    window.set_widget_name(WINDOW_NAME);
    pick_again.connect_clicked(glib::clone!(
        #[weak]
        window,
        #[weak]
        app,
        move |_| {
            window.close();
            // Let the editor disappear before the screen is captured.
            glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || {
                super::start(&app)
            });
        }
    ));

    editor.show(color);
    editor.rebuild_history();
    // The editor owns itself for as long as the window is open.
    let holder = std::cell::RefCell::new(Some(editor));
    window.connect_close_request(move |_| {
        holder.take();
        glib::Propagation::Proceed
    });
    widgets::close_on_focus_loss(&window);
    window.present();
}

fn copy_button() -> gtk::Button {
    gtk::Button::builder()
        .child(&widgets::icon("kairo-copy", 18))
        .tooltip_text("Copy")
        .valign(gtk::Align::Center)
        .css_classes(["flat"])
        .build()
}

/// WCAG 2 rating for normal text, with the large-text pass noted.
fn rating(ratio: f64) -> &'static str {
    if ratio >= 7.0 {
        "AAA"
    } else if ratio >= 4.5 {
        "AA"
    } else if ratio >= 3.0 {
        "AA large text only"
    } else {
        "Fails"
    }
}

impl Editor {
    fn show(&self, color: Rgb) {
        self.color.set(color);
        self.hero.queue_draw();
        self.hero_label.set_label(&color.hex());
        // Pick whichever text color reads better on the swatch.
        let on_light = color.contrast(BLACK) >= color.contrast(WHITE);
        self.hero_label.remove_css_class("on-light");
        self.hero_label.remove_css_class("on-dark");
        self.hero_label
            .add_css_class(if on_light { "on-light" } else { "on-dark" });

        for (format, row) in &self.format_rows {
            let text = format.format(color);
            let text = match format {
                Format::Name if !color.nearest_name().1 => format!("≈ {text}"),
                _ => text,
            };
            row.set_subtitle(&text);
        }
        for (bg, row) in &self.contrast_rows {
            let ratio = color.contrast(*bg);
            row.set_subtitle(&format!("{ratio:.2}:1 · {}", rating(ratio)));
        }
    }

    fn rebuild_history(self: &Rc<Self>) {
        while let Some(child) = self.history.first_child() {
            self.history.remove(&child);
        }
        let colors: Vec<Rgb> = ColorHistory::load()
            .colors
            .iter()
            .filter_map(|hex| Rgb::parse_hex(hex))
            .collect();
        if colors.is_empty() {
            self.history.append(&widgets::label(
                "Colors you pick will appear here.",
                &["page-subtitle"],
            ));
            return;
        }
        for color in colors {
            let chip = gtk::DrawingArea::builder()
                .content_width(30)
                .content_height(30)
                .build();
            chip.set_draw_func(move |_, cr, w, h| draw_swatch(cr, color, w, h));
            let button = gtk::Button::builder()
                .child(&chip)
                .tooltip_text(color.hex())
                .css_classes(["flat", "history-swatch"])
                .build();
            let e = Rc::downgrade(self);
            button.connect_clicked(move |_| {
                if let Some(e) = e.upgrade() {
                    e.show(color);
                }
            });
            self.history.append(&button);
        }
    }
}

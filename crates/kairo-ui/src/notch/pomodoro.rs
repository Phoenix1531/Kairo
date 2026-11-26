//! Focus: the Pomodoro timer. It runs in kairod, so it keeps going (and
//! the Notch keeps counting) with this panel closed.

use std::cell::RefCell;
use std::f64::consts::PI;
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gtk::glib;
use kairo_config::{Config, NotchConfig};

use crate::daemon::{self, Pomodoro, PomodoroAction};

/// The phase's color in the ring, as in the Notch.
fn phase_color(phase: &str) -> (f64, f64, f64) {
    match phase {
        "short-break" => (0.259, 0.780, 0.718),
        "long-break" => (0.655, 0.545, 0.980),
        _ => (0.941, 0.314, 0.431),
    }
}

fn phase_label(phase: &str) -> &'static str {
    match phase {
        "short-break" => "Short break",
        "long-break" => "Long break",
        _ => "Focus",
    }
}

fn minutes(config: &NotchConfig, phase: &str) -> u32 {
    match phase {
        "short-break" => config.short_break_minutes,
        "long-break" => config.long_break_minutes,
        _ => config.focus_minutes,
    }
}

fn now_ms() -> i64 {
    glib::real_time() / 1000
}

pub fn page() -> gtk::Widget {
    let state: Rc<RefCell<Option<Pomodoro>>> = Rc::new(RefCell::new(None));
    let lengths = Rc::new(RefCell::new(Config::load().unwrap_or_default().notch));

    // Left: the ring, the time inside it.
    let ring = gtk::DrawingArea::builder().content_width(210).content_height(210).valign(gtk::Align::Center).build();
    let time = gtk::Label::builder().css_classes(["pomodoro-time"]).build();
    let phase = gtk::Label::builder().css_classes(["notch-muted"]).build();
    let center = gtk::Box::builder().orientation(gtk::Orientation::Vertical).halign(gtk::Align::Center).valign(gtk::Align::Center).build();
    center.append(&time);
    center.append(&phase);
    let overlay = gtk::Overlay::builder().child(&ring).margin_start(24).build();
    overlay.add_overlay(&center);

    // Right: where you are in the rounds, the controls, the lengths.
    let round = gtk::Label::builder().css_classes(["notch-heading"]).build();
    let dots = gtk::Box::builder().spacing(6).halign(gtk::Align::Center).build();
    let next = gtk::Label::builder().css_classes(["notch-muted"]).build();
    let reset = super::round("view-refresh-symbolic", "Start over", false);
    let toggle = super::round("media-playback-start-symbolic", "Start", true);
    let skip = super::round("media-skip-forward-symbolic", "End this phase now", false);
    let buttons = gtk::Box::builder().spacing(14).halign(gtk::Align::Center).margin_top(6).margin_bottom(6).build();
    for b in [&reset, &toggle, &skip] {
        buttons.append(b);
    }
    let steppers = gtk::Grid::builder().row_spacing(8).column_spacing(8).column_homogeneous(true).build();
    type Field = fn(&mut NotchConfig) -> &mut u32;
    let fields: [(&str, &str, u32, Field); 4] = [
        ("Focus", "m", 120, |c| &mut c.focus_minutes),
        ("Break", "m", 60, |c| &mut c.short_break_minutes),
        ("Long", "m", 90, |c| &mut c.long_break_minutes),
        ("Rounds", "", 12, |c| &mut c.rounds),
    ];
    for (i, (name, unit, max, field)) in fields.into_iter().enumerate() {
        steppers.attach(&stepper(&lengths, name, unit, max, field), (i % 2) as i32, (i / 2) as i32, 1, 1);
    }
    let hint = gtk::Label::builder()
        .label("Breaks start by themselves. Focus waits for you.")
        .css_classes(["notch-muted", "caption"])
        .build();
    let right = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).hexpand(true).valign(gtk::Align::Center).build();
    for w in [round.upcast_ref::<gtk::Widget>(), dots.upcast_ref(), next.upcast_ref(), buttons.upcast_ref(), steppers.upcast_ref(), hint.upcast_ref()] {
        right.append(w);
    }

    let page = gtk::Box::builder().spacing(40).css_classes(["notch-page"]).build();
    page.append(&overlay);
    page.append(&right);

    let (s, l) = (state.clone(), lengths.clone());
    ring.set_draw_func(move |_, cr, w, h| {
        let Some((phase, running, ends_at, left, ..)) = s.borrow().clone() else { return };
        let total = 60_000.0 * f64::from(minutes(&l.borrow(), &phase).max(1));
        let remaining = if running { (ends_at - now_ms()).max(0) } else { left } as f64;
        let (cx, cy) = (f64::from(w) / 2.0, f64::from(h) / 2.0);
        let r = cx.min(cy) - 8.0;
        cr.set_line_width(8.0);
        cr.set_source_rgba(0.85, 0.87, 0.91, 0.1);
        cr.arc(cx, cy, r, 0.0, 2.0 * PI);
        let _ = cr.stroke();
        let (red, green, blue) = phase_color(&phase);
        cr.set_source_rgb(red, green, blue);
        cr.set_line_cap(gtk::cairo::LineCap::Round);
        let fraction = (remaining / total).clamp(0.0, 1.0);
        cr.arc(cx, cy, r, -PI / 2.0, -PI / 2.0 + 2.0 * PI * fraction);
        let _ = cr.stroke();
    });

    let refresh = {
        let (state, lengths, ring, time, phase, round, dots, next, toggle) = (
            state.clone(),
            lengths.clone(),
            ring.clone(),
            time.clone(),
            phase.clone(),
            round.clone(),
            dots.clone(),
            next.clone(),
            toggle.clone(),
        );
        let drawn = std::cell::Cell::new(None);
        move || {
            let Some((name, running, ends_at, left, done, total, started)) = state.borrow().clone() else {
                time.set_label("–:––");
                phase.set_label("Service not running");
                return;
            };
            let ms = if running { (ends_at - now_ms()).max(0) } else { left };
            let secs = (ms + 999) / 1000;
            time.set_label(&format!("{}:{:02}", secs / 60, secs % 60));
            phase.set_label(&if running || !started {
                phase_label(&name).to_owned()
            } else {
                format!("{} · paused", phase_label(&name))
            });
            let total = total.max(1);
            let focusing = name == "focus";
            round.set_label(&if focusing {
                format!("Focus {} of {total}", (done + 1).min(total))
            } else {
                format!("{} · {done} of {total} done", phase_label(&name))
            });
            if drawn.replace(Some((done, total, focusing))) != Some((done, total, focusing)) {
                while let Some(child) = dots.first_child() {
                    dots.remove(&child);
                }
                for i in 0..total {
                    let class = if i < done { "done" } else if i == done && focusing { "now" } else { "todo" };
                    dots.append(&gtk::Box::builder().css_classes(["pomodoro-dot", class]).build());
                }
            }
            let coming = match name.as_str() {
                "focus" if done + 1 >= total => "long-break",
                "focus" => "short-break",
                _ => "focus",
            };
            next.set_label(&format!("{} {}:00 next", phase_label(coming), minutes(&lengths.borrow(), coming)));
            let (icon, tip) = if running {
                ("media-playback-pause-symbolic", "Pause")
            } else if started {
                ("media-playback-start-symbolic", "Resume")
            } else {
                ("media-playback-start-symbolic", "Start")
            };
            toggle.set_icon_name(icon);
            toggle.set_tooltip_text(Some(tip));
            ring.queue_draw();
        }
    };

    // The countdown ticks locally; kairod is asked now and then.
    let fetch = {
        let (state, refresh) = (state.clone(), refresh.clone());
        move || {
            lengths.replace(Config::load().unwrap_or_default().notch);
            let (state, refresh) = (state.clone(), refresh.clone());
            glib::spawn_future_local(async move {
                state.replace(daemon::pomodoro().await);
                refresh();
            });
        }
    };
    super::every(&page, Duration::from_secs(2), fetch.clone());
    super::every(&page, Duration::from_millis(250), refresh);

    for (button, action) in [(&toggle, PomodoroAction::Toggle), (&reset, PomodoroAction::Reset), (&skip, PomodoroAction::Skip)] {
        let fetch = fetch.clone();
        button.connect_clicked(move |_| {
            let fetch = fetch.clone();
            glib::spawn_future_local(async move {
                daemon::pomodoro_do(action).await;
                fetch();
            });
        });
    }
    page.upcast()
}

/// "− Focus 25m +": a length, saved to the config as it changes (kairod
/// uses it from the next start).
fn stepper(
    lengths: &Rc<RefCell<NotchConfig>>,
    name: &'static str,
    unit: &'static str,
    max: u32,
    field: fn(&mut NotchConfig) -> &mut u32,
) -> gtk::Box {
    let label = gtk::Label::builder().hexpand(true).build();
    let show = {
        let label = label.clone();
        move |value: u32| label.set_label(&format!("{name} {value}{unit}"))
    };
    show(*field(&mut lengths.borrow_mut()));
    let stepper = gtk::Box::builder().css_classes(["notch-stepper"]).build();
    let less = gtk::Button::builder().icon_name("list-remove-symbolic").tooltip_text(format!("Less {}", name.to_lowercase())).build();
    let more = gtk::Button::builder().icon_name("list-add-symbolic").tooltip_text(format!("More {}", name.to_lowercase())).build();
    stepper.append(&less);
    stepper.append(&label);
    stepper.append(&more);
    for (button, step) in [(&less, -1i64), (&more, 1)] {
        let (lengths, show) = (lengths.clone(), show.clone());
        button.connect_clicked(move |_| {
            let mut config = lengths.borrow_mut();
            let value = (i64::from(*field(&mut config)) + step).clamp(1, i64::from(max)) as u32;
            *field(&mut config) = value;
            drop(config);
            show(value);
            crate::shell::change_config(|c| *field(&mut c.notch) = value);
        });
    }
    stepper
}

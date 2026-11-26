//! Speed: an internet speed test (latency, download, upload) against
//! Cloudflare's speed-test servers, only when Start is pressed.

use std::cell::{Cell, RefCell};
use std::f64::consts::PI;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

use adw::prelude::*;
use gtk::glib;
use kairo_notch::speed::{self, Progress};

enum Message {
    Progress(Progress),
    Done(Result<speed::Result, String>),
}

thread_local! {
    /// The last finished test, shown again when the panel reopens.
    static LAST: RefCell<Option<speed::Result>> = const { RefCell::new(None) };
}

/// The gauge's full scale, on a log scale: 1 Gbit/s.
const GAUGE_MAX: f64 = 1000.0;
/// The gauge sweeps 270°, open at the bottom.
const START: f64 = 0.75 * PI;
const SWEEP: f64 = 1.5 * PI;

/// A reading on the right: name, value, unit.
fn reading(name: &str, unit: &str) -> (gtk::Box, gtk::Label) {
    let value = gtk::Label::builder().label("–").css_classes(["notch-big"]).build();
    let row = gtk::Box::builder().spacing(8).css_classes(["notch-card", "slim"]).build();
    row.append(&gtk::Label::builder().label(name).xalign(0.0).hexpand(true).css_classes(["notch-muted"]).build());
    row.append(&value);
    row.append(&gtk::Label::builder().label(unit).width_chars(4).xalign(0.0).css_classes(["notch-muted", "caption"]).build());
    (row, value)
}

pub fn page() -> gtk::Widget {
    // Left: the gauge.
    let level = Rc::new(Cell::new(0.0f64));
    let gauge = gtk::DrawingArea::builder().content_width(230).content_height(200).valign(gtk::Align::Center).build();
    let l = level.clone();
    gauge.set_draw_func(move |_, cr, w, h| {
        let (cx, cy) = (f64::from(w) / 2.0, f64::from(h) / 2.0 + 12.0);
        let r = (f64::from(w) / 2.0).min(f64::from(h) / 2.0) - 4.0;
        cr.set_line_width(10.0);
        cr.set_line_cap(gtk::cairo::LineCap::Round);
        cr.set_source_rgba(0.85, 0.87, 0.91, 0.1);
        cr.arc(cx, cy, r, START, START + SWEEP);
        let _ = cr.stroke();
        let fraction = ((1.0 + l.get()).ln() / (1.0 + GAUGE_MAX).ln()).clamp(0.0, 1.0);
        if fraction > 0.0 {
            cr.set_source_rgb(0.655, 0.545, 0.980);
            cr.arc(cx, cy, r, START, START + SWEEP * fraction);
            let _ = cr.stroke();
        }
    });
    let speed_now = gtk::Label::builder().label("–").css_classes(["pomodoro-time"]).build();
    let what = gtk::Label::builder().label("Mbps").css_classes(["notch-muted"]).build();
    let center = gtk::Box::builder().orientation(gtk::Orientation::Vertical).halign(gtk::Align::Center).valign(gtk::Align::Center).build();
    center.append(&speed_now);
    center.append(&what);
    let dial = gtk::Overlay::builder().child(&gauge).margin_start(24).build();
    dial.add_overlay(&center);

    // Right: the three readings, then start.
    let (ping_row, ping) = reading("Ping", "ms");
    let (down_row, down) = reading("Download", "Mbps");
    let (up_row, up) = reading("Upload", "Mbps");
    let status = gtk::Label::builder().wrap(true).xalign(0.0).hexpand(true).css_classes(["notch-muted", "caption"]).build();
    let start = gtk::Button::builder().label("Start test").valign(gtk::Align::Center).css_classes(["notch-pill"]).build();
    let footer = gtk::Box::builder().spacing(12).margin_top(4).build();
    footer.append(&status);
    footer.append(&start);
    let note = gtk::Label::builder()
        .label("Uses Cloudflare's public speed-test servers. Nothing is sent until you press Start, and then only test data.")
        .wrap(true)
        .xalign(0.0)
        .css_classes(["notch-muted", "caption"])
        .build();
    let right = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).hexpand(true).valign(gtk::Align::Center).build();
    for w in [ping_row.upcast_ref::<gtk::Widget>(), down_row.upcast_ref(), up_row.upcast_ref(), footer.upcast_ref(), note.upcast_ref()] {
        right.append(w);
    }

    let page = gtk::Box::builder().spacing(36).css_classes(["notch-page"]).build();
    page.append(&dial);
    page.append(&right);

    let set_gauge = {
        let (level, gauge, speed_now, what) = (level.clone(), gauge.clone(), speed_now.clone(), what.clone());
        move |mbps: f64, label: &str| {
            level.set(mbps);
            speed_now.set_label(&format!("{mbps:.0}"));
            what.set_label(label);
            gauge.queue_draw();
        }
    };
    let show = {
        let (ping, down, up, status, set_gauge) = (ping.clone(), down.clone(), up.clone(), status.clone(), set_gauge.clone());
        move |r: &speed::Result| {
            ping.set_label(&format!("{:.0}", r.latency_ms));
            down.set_label(&format!("{:.0}", r.download_mbps));
            up.set_label(&format!("{:.0}", r.upload_mbps));
            set_gauge(r.download_mbps, "Mbps download");
            status.set_label(&match &r.server {
                Some(server) => format!("Tested against Cloudflare's {server} data centre"),
                None => "Done".to_owned(),
            });
        }
    };
    match LAST.with_borrow(Clone::clone) {
        Some(last) => {
            show(&last);
            start.set_label("Test again");
        }
        None => status.set_label("How fast is your connection right now?"),
    }

    start.connect_clicked(move |button| {
        button.set_sensitive(false);
        button.set_label("Testing…");
        for v in [&ping, &down, &up] {
            v.set_label("–");
        }
        set_gauge(0.0, "Mbps");
        status.set_label("Measuring ping…");
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let progress = sender.clone();
            let result = speed::run(move |p| {
                let _ = progress.send(Message::Progress(p));
            });
            let _ = sender.send(Message::Done(result.map_err(|e| e.to_string())));
        });
        let (button, status, ping, down, up, show, set_gauge) =
            (button.clone(), status.clone(), ping.clone(), down.clone(), up.clone(), show.clone(), set_gauge.clone());
        glib::timeout_add_local(Duration::from_millis(100), move || {
            while let Ok(message) = receiver.try_recv() {
                match message {
                    Message::Progress(Progress::Latency(ms)) => ping.set_label(&format!("{ms:.0}")),
                    Message::Progress(Progress::Download(mbps)) => {
                        status.set_label("Measuring download…");
                        down.set_label(&format!("{mbps:.0}"));
                        set_gauge(mbps, "Mbps download");
                    }
                    Message::Progress(Progress::Upload(mbps)) => {
                        status.set_label("Measuring upload…");
                        up.set_label(&format!("{mbps:.0}"));
                        set_gauge(mbps, "Mbps upload");
                    }
                    Message::Done(result) => {
                        button.set_sensitive(true);
                        button.set_label("Test again");
                        match result {
                            Ok(r) => {
                                show(&r);
                                LAST.with_borrow_mut(|last| *last = Some(r));
                            }
                            Err(e) => status.set_label(&e),
                        }
                        return glib::ControlFlow::Break;
                    }
                }
            }
            glib::ControlFlow::Continue
        });
    });
    page.upcast()
}

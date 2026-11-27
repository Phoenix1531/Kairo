//! Screen Time (docs/PLAN.md §4): which apps you used on a day or over a
//! week, and when, from the history kairod records (`kairo_usage`).
//! Everything stays on this computer; only app ids are kept.

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::{gio, glib};
use kairo_config::{AppTimer, Config};
use kairo_core::UtilityId;
use kairo_ipc::DaemonProxy;
use kairo_platform::gnome_extension::{self, ExtensionState};
use kairo_usage::{Span, Store};

use crate::{daemon, shell, widgets};

const WINDOW_NAME: &str = "kairo-screen-time";
/// Tallest bar of a chart, in pixels.
const CHART_HEIGHT: i32 = 110;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Range {
    Day,
    Week,
}

struct View {
    window: adw::ApplicationWindow,
    stack: gtk::Stack,
    /// Why nothing is being recorded, when the extension can't.
    notice: gtk::Label,
    period: gtk::Label,
    total: gtk::Label,
    compare: gtk::Label,
    chart: gtk::Box,
    axis: gtk::Box,
    list: gtk::ListBox,
    timers: gtk::ListBox,
    day_button: gtk::ToggleButton,
    back: gtk::Button,
    forward: gtk::Button,
    today: gtk::Button,
    range: Cell<Range>,
    /// The day shown, or the last day of the week shown: 0 today, -1
    /// yesterday.
    day: Cell<i64>,
}

pub fn present(app: &adw::Application) {
    if let Some(window) = app.windows().into_iter().find(|w| w.widget_name() == WINDOW_NAME) {
        window.present();
        return;
    }

    let day_button = gtk::ToggleButton::builder().label("Day").active(true).build();
    let week_button = gtk::ToggleButton::builder().label("Week").group(&day_button).build();
    let switcher = gtk::Box::builder().css_classes(["linked"]).build();
    switcher.append(&day_button);
    switcher.append(&week_button);
    let header = adw::HeaderBar::builder().title_widget(&switcher).build();
    let back = gtk::Button::builder().icon_name("go-previous-symbolic").tooltip_text("Earlier").build();
    let forward = gtk::Button::builder().icon_name("go-next-symbolic").tooltip_text("Later").build();
    let today = gtk::Button::builder().label("Today").build();
    let nav = gtk::Box::builder().css_classes(["linked"]).build();
    nav.append(&back);
    nav.append(&today);
    nav.append(&forward);
    header.pack_start(&nav);

    let (scroller, body) = widgets::page_body(640);
    let notice = widgets::wrapping_label("", &["status-limited"]);
    notice.set_visible(false);
    body.append(&notice);
    let period = widgets::label("", &["usage-period"]);
    let total = widgets::label("", &["stat-value"]);
    let compare = widgets::wrapping_label("", &["card-body"]);
    let summary = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .css_classes(["kairo-card"])
        .build();
    summary.append(&period);
    summary.append(&total);
    summary.append(&compare);
    let chart = gtk::Box::builder().homogeneous(true).margin_top(16).build();
    let axis = gtk::Box::builder().homogeneous(true).margin_top(4).build();
    summary.append(&chart);
    summary.append(&axis);
    body.append(&summary);
    body.append(&widgets::label("Apps", &["usage-heading"]));
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list", "app-list"])
        .build();
    body.append(&list);
    body.append(&widgets::label("App Timers", &["usage-heading"]));
    body.append(&widgets::wrapping_label(
        "A daily limit for an app: you get a notification once it has had that much time today.",
        &["picker-hint"],
    ));
    let timers = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list", "app-list"])
        .build();
    body.append(&timers);
    body.append(&widgets::wrapping_label(
        "Kept only on this computer: which app had focus and for how long, never window titles. \
         Time without input for 5 minutes isn't counted, unless a video or call keeps the screen on.",
        &["picker-hint"],
    ));

    let off = adw::StatusPage::builder()
        .icon_name("kairo-screen-time")
        .title("Screen Time is off")
        .description(
            "When it's on, Kairo records which app has focus and for how long: only the app, \
             never window titles, and only on this computer.",
        )
        .build();
    let turn_on = gtk::Button::builder()
        .label("Turn On")
        .halign(gtk::Align::Center)
        .css_classes(["pill", "suggested-action"])
        .build();
    off.set_child(Some(&turn_on));
    let stack = gtk::Stack::new();
    stack.add_named(&scroller, Some("data"));
    stack.add_named(&off, Some("off"));

    let view = adw::ToolbarView::new();
    view.add_top_bar(&header);
    view.set_content(Some(&stack));
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Screen Time")
        .default_width(560)
        .default_height(680)
        .content(&view)
        .build();
    window.set_widget_name(WINDOW_NAME);

    let v = Rc::new(View {
        window: window.clone(),
        stack,
        notice,
        period,
        total,
        compare,
        chart,
        axis,
        list,
        timers,
        day_button: day_button.clone(),
        back: back.clone(),
        forward: forward.clone(),
        today: today.clone(),
        range: Cell::new(Range::Day),
        day: Cell::new(0),
    });
    for (button, range) in [(&day_button, Range::Day), (&week_button, Range::Week)] {
        let v = Rc::downgrade(&v);
        button.connect_toggled(move |button| {
            if let (true, Some(v)) = (button.is_active(), v.upgrade()) {
                v.range.set(range);
                v.refresh();
            }
        });
    }
    for (button, step) in [(&back, -1), (&forward, 1), (&today, 0)] {
        let v = Rc::downgrade(&v);
        button.connect_clicked(move |_| {
            let Some(v) = v.upgrade() else { return };
            let days = if v.range.get() == Range::Week { 7 } else { 1 };
            v.day.set(if step == 0 { 0 } else { (v.day.get() + step * days).min(0) });
            v.refresh();
        });
    }
    let weak = Rc::downgrade(&v);
    turn_on.connect_clicked(move |_| {
        shell::enable(UtilityId::ScreenTime);
        if let Some(v) = weak.upgrade() {
            v.refresh();
        }
    });
    // Current whenever it's looked at, and while it stays open.
    let weak = Rc::downgrade(&v);
    window.connect_is_active_notify(move |window| {
        if let (true, Some(v)) = (window.is_active(), weak.upgrade()) {
            v.refresh();
        }
    });
    let weak = Rc::downgrade(&v);
    glib::timeout_add_seconds_local(60, move || match weak.upgrade() {
        Some(v) => {
            v.refresh();
            glib::ControlFlow::Continue
        }
        None => glib::ControlFlow::Break,
    });
    let holder = std::cell::RefCell::new(Some(v.clone()));
    window.connect_close_request(move |_| {
        holder.take();
        glib::Propagation::Proceed
    });
    window.present();
    // Development aid for previews, where clicks are unreliable.
    #[cfg(debug_assertions)]
    if std::env::var_os("KAIRO_SCREEN_TIME_WEEK").is_some() {
        week_button.set_active(true);
    }
    v.refresh();
}

impl View {
    fn refresh(self: &Rc<Self>) {
        if !Config::load().unwrap_or_default().utility(UtilityId::ScreenTime).enabled {
            self.stack.set_visible_child_name("off");
            return;
        }
        self.stack.set_visible_child_name("data");
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let state = daemon::run_async(async {
                let conn = zbus::Connection::session().await.ok()?;
                Some(gnome_extension::state(&conn).await)
            })
            .await
            .flatten();
            let Some(v) = weak.upgrade() else { return };
            let why = match state {
                Some(ExtensionState::NeedsRelogin) => Some(
                    "Not recording yet: log out and back in, so GNOME loads Kairo's updated extension.".to_owned(),
                ),
                Some(ExtensionState::Disabled) => Some(
                    "Not recording: Kairo's GNOME extension is turned off (Kairo → Clipboard Manager turns it on)."
                        .to_owned(),
                ),
                Some(ExtensionState::NotInstalled) => {
                    Some("Not recording: Kairo's GNOME extension isn't installed.".to_owned())
                }
                Some(ExtensionState::Error(e)) => Some(format!("Not recording: Kairo's GNOME extension failed: {e}")),
                _ => None,
            };
            v.notice.set_visible(why.is_some());
            v.notice.set_label(why.as_deref().unwrap_or(""));
        });
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            // What kairod is counting right now isn't in the database yet.
            let pending = daemon::run_async(async {
                let conn = zbus::Connection::session().await?;
                DaemonProxy::new(&conn).await?.screen_time_pending().await
            })
            .await
            .and_then(Result::ok)
            .filter(|(app, _)| !app.is_empty())
            .map(|(app, start)| Span { app, start, end: glib::real_time() / 1_000_000 });
            if let Some(v) = weak.upgrade() {
                v.show(pending.as_ref());
            }
        });
    }

    fn show(self: &Rc<Self>, pending: Option<&Span>) {
        let store = match Store::open_default() {
            Ok(store) => store,
            Err(e) => {
                self.compare.set_label(&format!("Couldn't read the history: {e}"));
                return;
            }
        };
        let config = Config::load().unwrap_or_default();
        let keep_days = i64::from(config.screen_time.keep_days);
        let day = self.day.get();
        let week = self.range.get() == Range::Week;
        // Seconds per app between two times, with what kairod hasn't written.
        let totals = |from: i64, to: i64| -> Vec<(String, i64)> {
            let mut totals = store.totals(from, to).unwrap_or_default();
            if let Some(span) = pending {
                let secs = overlap(span, from, to);
                if secs > 0 {
                    match totals.iter_mut().find(|(app, _)| *app == span.app) {
                        Some((_, total)) => *total += secs,
                        None => totals.push((span.app.clone(), secs)),
                    }
                }
            }
            totals.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            totals
        };
        let sum = |from: i64, to: i64| -> i64 { totals(from, to).iter().map(|(_, s)| s).sum() };

        // The days shown, oldest first, as their local midnights.
        let first = if week { day - 6 } else { day };
        let starts: Vec<i64> = (first..=day + 1).map(midnight).collect();
        let (from, to) = (starts[0], starts[starts.len() - 1]);
        let apps = totals(from, to);
        let total: i64 = apps.iter().map(|(_, s)| s).sum();

        self.period.set_label(&if week {
            format!("{} – {}", date(from, "%-d %b"), date(to - 1, "%-d %b"))
        } else {
            day_name(day)
        });
        self.total.set_label(&duration(total));
        // Compared with the same stretch just before; a stretch still under
        // way (it includes today) only up to the same time of day.
        let shift = if week { 7 } else { 1 };
        let now = glib::real_time() / 1_000_000;
        let before_end = if day == 0 { now - shift * 86_400 } else { from };
        let before = sum(midnight(first - shift), before_end);
        let than = match (week, day == 0) {
            (true, true) => "the week before by this time",
            (true, false) => "the 7 days before",
            (false, true) => "yesterday by this time",
            (false, false) => "the day before",
        };
        self.compare.set_label(&if week {
            let days = starts.len() as i64 - 1;
            format!("Daily average {} · {}", duration(total / days), change(total, before, than))
        } else {
            change(total, before, than)
        });

        clear(&self.chart);
        clear(&self.axis);
        if week {
            // A bar per day, with its time; clicking one opens that day.
            let per_day: Vec<i64> = starts.windows(2).map(|w| sum(w[0], w[1])).collect();
            let most = per_day.iter().copied().max().unwrap_or(0).max(1);
            for (i, secs) in per_day.iter().enumerate() {
                let offset = first + i as i64;
                let bar = self.bar(*secs as f64 / most as f64, &duration(*secs), offset == day, Some(&short(*secs)));
                let button = gtk::Button::builder().child(&bar).css_classes(["flat", "chart-column"]).build();
                button.set_tooltip_text(Some(&format!("{}: {}", day_name(offset), duration(*secs))));
                let v = Rc::downgrade(self);
                button.connect_clicked(move |_| {
                    if let Some(v) = v.upgrade() {
                        v.day.set(offset);
                        v.day_button.set_active(true);
                        v.refresh();
                    }
                });
                self.chart.append(&button);
                self.axis.append(&axis_label(&date(starts[i], "%a %-d")));
            }
        } else {
            // When: each hour's share of an hour. (A day with a clock change
            // has 23 or 25; the extra hour folds into its neighbour.)
            let mut hours = [0i64; 24];
            for (start, secs) in store.slots(from, to).unwrap_or_default() {
                hours[((start - from) / 3600).clamp(0, 23) as usize] += secs;
            }
            if let Some(span) = pending {
                for (h, secs) in hours.iter_mut().enumerate() {
                    let start = from + h as i64 * 3600;
                    *secs += overlap(span, start, start + 3600);
                }
            }
            let now_hour = (day == 0).then(|| ((glib::real_time() / 1_000_000 - from) / 3600) as usize);
            for (h, secs) in hours.iter().enumerate() {
                let bar = self.bar((*secs as f64 / 3600.0).min(1.0), &duration(*secs), now_hour == Some(h), None);
                bar.set_tooltip_text(Some(&format!("{h:02}:00–{:02}:00: {}", (h + 1) % 24, duration(*secs))));
                self.chart.append(&bar);
                self.axis.append(&axis_label(if h % 6 == 0 { HOURS[h / 6] } else { "" }));
            }
        }

        // Older than the history kept: nothing to go back to.
        self.back.set_sensitive(first - 1 > -keep_days);
        self.forward.set_sensitive(day < 0);
        self.today.set_sensitive(day < 0);

        self.list.remove_all();
        let most = apps.first().map_or(1, |(_, s)| (*s).max(1));
        for (app, secs) in &apps {
            self.list.append(&self.row(app, *secs, most, total));
        }
        if apps.is_empty() {
            let text = if day == 0 && !week {
                "Nothing recorded yet today. Use your apps and look again in a while."
            } else {
                "Nothing recorded for this time."
            };
            let empty = widgets::wrapping_label(text, &["card-body", "app-list-empty"]);
            self.list.append(&gtk::ListBoxRow::builder().activatable(false).child(&empty).build());
        }

        // Timers go by today, whichever day is shown; new ones can be set
        // for any app used this week.
        let today = totals(midnight(0), midnight(1));
        let week: Vec<String> = totals(midnight(-6), midnight(1)).into_iter().map(|(app, _)| app).collect();
        self.show_timers(&config.screen_time.timers, &today, week);
    }

    fn show_timers(self: &Rc<Self>, timers: &[AppTimer], today: &[(String, i64)], week: Vec<String>) {
        self.timers.remove_all();
        for timer in timers {
            let used = today.iter().find(|(app, _)| *app == timer.app).map_or(0, |(_, s)| *s);
            let limit = i64::from(timer.minutes) * 60;
            let (_, icon) = describe(&timer.app);
            let image = match icon {
                Some(icon) => gtk::Image::from_gicon(&icon),
                None => gtk::Image::from_icon_name("kairo-app-manager-muted"),
            };
            image.set_pixel_size(32);
            let title = widgets::label(&timer.name, &["clip-title"]);
            title.set_ellipsize(gtk::pango::EllipsizeMode::End);
            let bar = gtk::ProgressBar::builder()
                .fraction((used as f64 / limit.max(1) as f64).min(1.0))
                .css_classes(if used >= limit { vec!["usage-bar", "timer-up"] } else { vec!["usage-bar"] })
                .build();
            let text = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).hexpand(true).valign(gtk::Align::Center).build();
            text.append(&title);
            text.append(&bar);
            let used_text = if used < 60 { "0m".to_owned() } else { short(used) };
            let figures = widgets::label(&format!("{used_text} / {}", short(limit)), &["app-size"]);
            figures.set_valign(gtk::Align::Center);
            let remove = gtk::Button::builder()
                .icon_name("user-trash-symbolic")
                .tooltip_text("Remove this timer")
                .valign(gtk::Align::Center)
                .css_classes(["flat", "circular"])
                .build();
            let (weak, app) = (Rc::downgrade(self), timer.app.clone());
            remove.connect_clicked(move |_| {
                let app = app.clone();
                shell::change_config(move |c| c.screen_time.timers.retain(|t| t.app != app));
                if let Some(v) = weak.upgrade() {
                    v.refresh();
                }
            });
            let content = gtk::Box::builder().spacing(12).css_classes(["app-row"]).build();
            content.append(&image);
            content.append(&text);
            content.append(&figures);
            content.append(&remove);
            self.timers.append(&gtk::ListBoxRow::builder().activatable(false).child(&content).build());
        }
        let add = gtk::Button::builder().label("+ Add app timer").halign(gtk::Align::Center).css_classes(["flat"]).build();
        let candidates: Vec<String> = week.into_iter().filter(|app| !timers.iter().any(|t| t.app == *app)).collect();
        add.set_sensitive(!candidates.is_empty());
        if candidates.is_empty() {
            add.set_tooltip_text(Some("Apps you use show up here once Screen Time has recorded them"));
        }
        let weak = Rc::downgrade(self);
        add.connect_clicked(move |_| {
            if let Some(v) = weak.upgrade() {
                v.add_timer(&candidates);
            }
        });
        self.timers.append(&gtk::ListBoxRow::builder().activatable(false).child(&add).build());
    }

    /// Asks for an app (one used this week) and its daily minutes.
    fn add_timer(self: &Rc<Self>, apps: &[String]) {
        let names: Vec<String> = apps.iter().map(|app| describe(app).0).collect();
        let pick = gtk::DropDown::from_strings(&names.iter().map(String::as_str).collect::<Vec<_>>());
        let minutes = gtk::SpinButton::with_range(5.0, 720.0, 5.0);
        minutes.set_value(30.0);
        let row = gtk::Box::builder().spacing(8).halign(gtk::Align::Center).build();
        row.append(&minutes);
        row.append(&widgets::label("minutes a day", &[]));
        let form = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).build();
        form.append(&pick);
        form.append(&row);
        let dialog = adw::AlertDialog::builder()
            .heading("Add an App Timer")
            .body("You'll get a notification once the app has had this much time today.")
            .extra_child(&form)
            .close_response("cancel")
            .default_response("add")
            .build();
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("add", "Add Timer");
        dialog.set_response_appearance("add", adw::ResponseAppearance::Suggested);
        let (weak, apps) = (Rc::downgrade(self), apps.to_vec());
        dialog.choose(&self.window, gio::Cancellable::NONE, move |response| {
            let i = pick.selected() as usize;
            let (Some(app), Some(name)) = (apps.get(i), names.get(i)) else { return };
            if response != "add" {
                return;
            }
            // Minutes typed but not yet confirmed with Enter.
            minutes.update();
            let timer = AppTimer { app: app.clone(), name: name.clone(), minutes: minutes.value() as u32 };
            shell::change_config(move |c| {
                c.screen_time.timers.retain(|t| t.app != timer.app);
                c.screen_time.timers.push(timer);
            });
            if let Some(v) = weak.upgrade() {
                v.refresh();
            }
        });
    }

    /// One chart column: a bar `fraction` of the chart's height, its value
    /// above it if given; `selected` in the accent color.
    fn bar(&self, fraction: f64, tooltip: &str, selected: bool, value: Option<&str>) -> gtk::Box {
        let column = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(4)
            .height_request(CHART_HEIGHT + if value.is_some() { 20 } else { 0 })
            .tooltip_text(tooltip)
            .build();
        let spacer = gtk::Box::builder().vexpand(true).build();
        column.append(&spacer);
        if let Some(value) = value {
            let label = widgets::label(value, &["chart-value"]);
            label.set_halign(gtk::Align::Center);
            column.append(&label);
        }
        let height = (fraction * f64::from(CHART_HEIGHT)).round() as i32;
        let bar = gtk::Box::builder()
            .height_request(height.max(if fraction > 0.0 { 3 } else { 1 }))
            .margin_start(2)
            .margin_end(2)
            .css_classes(if selected { vec!["chart-bar", "selected"] } else { vec!["chart-bar"] })
            .build();
        column.append(&bar);
        column
    }

    fn row(self: &Rc<Self>, app: &str, secs: i64, most: i64, total: i64) -> gtk::ListBoxRow {
        let (name, icon) = describe(app);
        let image = match icon {
            Some(icon) => gtk::Image::from_gicon(&icon),
            None => gtk::Image::from_icon_name("kairo-app-manager-muted"),
        };
        image.set_pixel_size(32);
        let title = widgets::label(&name, &["clip-title"]);
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        let bar = gtk::ProgressBar::builder()
            .fraction(secs as f64 / most as f64)
            .css_classes(["usage-bar"])
            .build();
        let text = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .hexpand(true)
            .valign(gtk::Align::Center)
            .build();
        text.append(&title);
        text.append(&bar);
        let size = widgets::label(&duration(secs), &["app-size"]);
        size.set_xalign(1.0);
        let share = widgets::label(&format!("{}%", (secs * 100 + total / 2) / total.max(1)), &["clip-subtitle"]);
        share.set_xalign(1.0);
        let figures = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .valign(gtk::Align::Center)
            .build();
        figures.append(&size);
        figures.append(&share);
        let forget = gtk::Button::builder()
            .icon_name("view-conceal-symbolic")
            .tooltip_text("Stop tracking this app")
            .valign(gtk::Align::Center)
            .css_classes(["flat", "circular", "clip-action"])
            .build();
        let (weak, app, name_) = (Rc::downgrade(self), app.to_owned(), name.clone());
        forget.connect_clicked(move |_| {
            if let Some(v) = weak.upgrade() {
                v.stop_tracking(&app, &name_);
            }
        });
        let content = gtk::Box::builder().spacing(12).css_classes(["app-row"]).build();
        content.append(&image);
        content.append(&text);
        content.append(&figures);
        content.append(&forget);
        gtk::ListBoxRow::builder().activatable(false).child(&content).build()
    }

    fn stop_tracking(self: &Rc<Self>, app: &str, name: &str) {
        let dialog = adw::AlertDialog::builder()
            .heading(format!("Stop tracking {name}?"))
            .body("Its history and any app timer for it are deleted, and it isn't counted from now on. You can track it again from Screen Time's settings in Kairo.")
            .close_response("cancel")
            .default_response("cancel")
            .build();
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("forget", "Stop Tracking");
        dialog.set_response_appearance("forget", adw::ResponseAppearance::Destructive);
        let (weak, app) = (Rc::downgrade(self), app.to_owned());
        dialog.choose(&self.window, gio::Cancellable::NONE, move |response| {
            if response != "forget" {
                return;
            }
            let app_ = app.clone();
            shell::change_config(move |c| {
                // Untracked, its timer could never run out.
                c.screen_time.timers.retain(|t| t.app != app_);
                if !c.screen_time.ignore_apps.contains(&app_) {
                    c.screen_time.ignore_apps.push(app_);
                }
            });
            if let Err(e) = Store::open_default().and_then(|s| s.forget(&app)) {
                eprintln!("kairo: screen time: {e}");
            }
            if let Some(v) = weak.upgrade() {
                v.refresh();
            }
        });
    }
}

/// An app's name and icon from its id: a desktop entry id, or `wmclass:X`
/// for windows GNOME couldn't match to an app.
pub fn describe(app: &str) -> (String, Option<gio::Icon>) {
    if let Some(info) = gio::DesktopAppInfo::new(app) {
        return (info.name().to_string(), info.icon());
    }
    let name = app.strip_prefix("wmclass:").unwrap_or(app);
    (name.strip_suffix(".desktop").unwrap_or(name).to_owned(), None)
}

/// Axis labels of the day chart, every 6 hours.
const HOURS: [&str; 4] = ["00", "06", "12", "18"];

fn clear(container: &gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

fn axis_label(text: &str) -> gtk::Label {
    let label = widgets::label(text, &["chart-axis"]);
    label.set_xalign(0.5);
    label
}

/// Seconds of `span` between `from` and `to`.
fn overlap(span: &Span, from: i64, to: i64) -> i64 {
    (span.end.min(to) - span.start.max(from)).max(0)
}

/// "Today", "Yesterday", or "Monday, 17 November".
fn day_name(offset: i64) -> String {
    match offset {
        0 => "Today".to_owned(),
        -1 => "Yesterday".to_owned(),
        _ => date(midnight(offset), "%A, %-d %B"),
    }
}

fn date(unix: i64, format: &str) -> String {
    glib::DateTime::from_unix_local(unix)
        .and_then(|d| d.format(format))
        .map(|s| s.to_string())
        .unwrap_or_default()
}

/// How `now` compares with `before`: "32 min more than the day before".
fn change(now: i64, before: i64, than: &str) -> String {
    let diff = now - before;
    if before == 0 {
        format!("Nothing recorded {than}")
    } else if diff.abs() < 60 {
        format!("About the same as {than}")
    } else {
        format!("{} {} than {than}", duration(diff.abs()), if diff > 0 { "more" } else { "less" })
    }
}

/// Local midnight `days` from today (0 today, 1 tomorrow), in Unix seconds.
fn midnight(days: i64) -> i64 {
    let now = glib::DateTime::now_local().expect("local time");
    let today = glib::DateTime::from_local(now.year(), now.month(), now.day_of_month(), 0, 0, 0.0)
        .expect("local midnight");
    today.add_days(days as i32).map_or(today.to_unix(), |d| d.to_unix())
}

/// `2h 5m`, `45m`, for chart labels; empty for nothing.
fn short(secs: i64) -> String {
    let minutes = secs / 60;
    match (minutes / 60, minutes % 60) {
        (0, 0) => String::new(),
        (0, m) => format!("{m}m"),
        (h, 0) => format!("{h}h"),
        (h, m) => format!("{h}h {m}m"),
    }
}

/// `2 h 05 min`, `45 min`, `< 1 min`.
fn duration(secs: i64) -> String {
    let minutes = secs / 60;
    match (minutes / 60, minutes % 60) {
        (0, 0) if secs > 0 => "< 1 min".to_owned(),
        (0, m) => format!("{m} min"),
        (h, m) => format!("{h} h {m:02} min"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_read_naturally() {
        assert_eq!(duration(0), "0 min");
        assert_eq!(duration(20), "< 1 min");
        assert_eq!(duration(45 * 60), "45 min");
        assert_eq!(duration(2 * 3600 + 5 * 60 + 30), "2 h 05 min");
        assert_eq!(short(30), "");
        assert_eq!(short(3 * 3600 + 7 * 60), "3h 7m");
        assert_eq!(change(3600, 1800, "the day before"), "30 min more than the day before");
        assert_eq!(change(1800, 0, "the day before"), "Nothing recorded the day before");
        assert_eq!(change(1810, 1800, "x"), "About the same as x");
    }
}

//! System: four cards (performance, network, power, this device), updated
//! every second while the panel is open.

use std::cell::Cell;
use std::time::{Duration, Instant};

use adw::prelude::*;
use gtk::{gio, glib};
use kairo_notch::system::{self, CpuTimes, Memory};

use super::History;

/// Seconds of history in the graphs.
const HISTORY: usize = 60;
/// Network graphs top out here, on a log scale: 1 Gbit/s.
const NET_MAX: f64 = 125_000_000.0;

fn card(title: &str, icon: &str) -> gtk::Box {
    let head = gtk::Box::builder().spacing(6).build();
    head.append(&gtk::Image::builder().icon_name(icon).pixel_size(14).build());
    head.append(&gtk::Label::builder().label(title).css_classes(["notch-muted", "caption"]).build());
    let card = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).hexpand(true).css_classes(["notch-card"]).build();
    card.append(&head);
    card
}

fn big() -> gtk::Label {
    gtk::Label::builder().xalign(0.0).css_classes(["notch-big"]).build()
}

fn muted(text: &str) -> gtk::Label {
    gtk::Label::builder().label(text).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["notch-muted", "caption"]).build()
}

fn bar() -> gtk::LevelBar {
    let bar = gtk::LevelBar::builder().max_value(1.0).valign(gtk::Align::End).vexpand(true).css_classes(["notch-bar"]).build();
    // One color whatever the level: these are readings, not warnings.
    for offset in [gtk::LEVEL_BAR_OFFSET_LOW, gtk::LEVEL_BAR_OFFSET_HIGH, gtk::LEVEL_BAR_OFFSET_FULL] {
        bar.remove_offset_value(Some(offset));
    }
    bar
}

/// One reading inside the performance card: a value, its name, a graph.
fn gauge(name: &str, graph: &impl IsA<gtk::Widget>) -> (gtk::Box, gtk::Label) {
    let value = big();
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).hexpand(true).build();
    column.append(&value);
    column.append(&muted(name));
    column.append(graph);
    (column, value)
}

pub fn page() -> gtk::Widget {
    let cpu_history = History::default();
    let ram_history = History::default();
    let down_history = History::default();
    let up_history = History::default();

    // Performance: CPU, memory, disk.
    let performance = card("Performance", "kairo-activity");
    let mut graphs = vec![super::sparkline(&cpu_history, HISTORY, 26), super::sparkline(&ram_history, HISTORY, 26)];
    let (cpu_column, cpu) = gauge("CPU", &graphs[0]);
    let (ram_column, ram) = gauge("Memory", &graphs[1]);
    let disk_bar = bar();
    let (disk_column, disk) = gauge("Disk used", &disk_bar);
    let readings = gtk::Box::builder().spacing(14).vexpand(true).build();
    readings.append(&cpu_column);
    readings.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    readings.append(&ram_column);
    readings.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    readings.append(&disk_column);
    performance.append(&readings);

    // Network: the connection, then down and up.
    let network = card("Network", "network-wireless-symbolic");
    let connection = gtk::Label::builder().label("Connected").xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["notch-big"]).build();
    let kind = muted("");
    let down = gtk::Label::builder().xalign(0.0).css_classes(["numeric"]).build();
    let up = gtk::Label::builder().xalign(0.0).css_classes(["numeric"]).build();
    let rates = gtk::Box::builder().spacing(10).vexpand(true).valign(gtk::Align::End).build();
    for (label, history) in [(&down, &down_history), (&up, &up_history)] {
        let graph = super::sparkline(history, HISTORY, 18);
        graph.set_width_request(60);
        rates.append(label);
        rates.append(&graph);
        graphs.push(graph);
    }
    network.append(&connection);
    network.append(&kind);
    network.append(&rates);
    glib::spawn_future_local(active_connection(connection.clone(), kind.clone()));

    // Power + Device merged into a single compact strip: battery%, temp,
    // uptime, swap — three inline stats, no bar.
    let status = card("Power · Device", "kairo-system");
    let status_row = gtk::Box::builder().spacing(18).hexpand(true).build();
    let battery_stat = inline_stat("Battery");
    let temp_stat = inline_stat("Temperature");
    let uptime_stat = inline_stat("Up for");
    status_row.append(&battery_stat.0);
    status_row.append(&temp_stat.0);
    status_row.append(&uptime_stat.0);
    status.append(&status_row);
    let swap = muted("");
    status.append(&swap);
    let (battery, charging) = (battery_stat.1, battery_stat.2);
    let (temperature, _temp_sub) = (temp_stat.1, temp_stat.2);
    let (uptime, _uptime_sub) = (uptime_stat.1, uptime_stat.2);

    // Top CPU-consuming apps.
    let top = card("Top apps", "kairo-activity");
    let top_rows: Vec<(gtk::Label, gtk::Label)> =
        (0..3).map(|_| (gtk::Label::builder().xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["notch-row-title"]).build(),
                        gtk::Label::builder().xalign(1.0).css_classes(["numeric", "notch-muted"]).build())).collect();
    for (name, pct) in &top_rows {
        let row = gtk::Box::builder().spacing(8).build();
        row.append(name);
        row.append(pct);
        top.append(&row);
    }

    let grid = gtk::Grid::builder().row_spacing(10).column_spacing(10).column_homogeneous(true).vexpand(true).css_classes(["notch-page"]).build();
    grid.attach(&performance, 0, 0, 1, 1);
    grid.attach(&network, 1, 0, 1, 1);
    grid.attach(&status, 0, 1, 1, 1);
    grid.attach(&top, 1, 1, 1, 1);

    let last_procs: Cell<std::collections::HashMap<u32, (String, u64)>> =
        Cell::new(system::processes().into_iter().map(|p| (p.pid, (p.name, p.ticks))).collect());

    let last_cpu = Cell::new(CpuTimes::read());
    let last_net: Cell<Option<((u64, u64), Instant)>> = Cell::new(None);
    let home = gio::File::for_path(glib::home_dir());
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    super::every(&grid, Duration::from_secs(1), move || {
        if let (Some(now), Some(before)) = (CpuTimes::read(), last_cpu.get()) {
            let usage = now.usage_since(&before);
            last_cpu.set(Some(now));
            super::push(&cpu_history, usage, HISTORY);
            cpu.set_label(&format!("{:.0}%", usage * 100.0));
        }
        if let Some(m) = Memory::read() {
            let used = m.used() as f64 / m.total.max(1) as f64;
            super::push(&ram_history, used, HISTORY);
            ram.set_label(&format!("{:.0}%", used * 100.0));
            ram.set_tooltip_text(Some(&format!("{} of {}", size(m.used()), size(m.total))));
            let swapped = m.swap_total.saturating_sub(m.swap_free);
            swap.set_label(&if m.swap_total > 0 { format!("Swap: {} used · {cores} CPU cores", size(swapped)) } else { format!("{cores} CPU cores") });
        }
        if let Ok(info) = home.query_filesystem_info("filesystem::size,filesystem::free", gio::Cancellable::NONE) {
            let total = info.attribute_uint64("filesystem::size");
            let free = info.attribute_uint64("filesystem::free");
            let used = total.saturating_sub(free) as f64 / total.max(1) as f64;
            disk.set_label(&format!("{:.0}%", used * 100.0));
            disk_bar.set_value(used);
            disk.set_tooltip_text(Some(&format!("{} free of {}", size(free), size(total))));
        }
        if let Some(bytes) = system::network_bytes() {
            if let Some(((rx, tx), at)) = last_net.get() {
                let secs = at.elapsed().as_secs_f64().max(0.001);
                let rate_down = bytes.0.saturating_sub(rx) as f64 / secs;
                let rate_up = bytes.1.saturating_sub(tx) as f64 / secs;
                down.set_label(&format!("↓ {}/s", size(rate_down as u64)));
                up.set_label(&format!("↑ {}/s", size(rate_up as u64)));
                let scale = |rate: f64| (1.0 + rate).ln() / (1.0 + NET_MAX).ln();
                super::push(&down_history, scale(rate_down), HISTORY);
                super::push(&up_history, scale(rate_up), HISTORY);
            }
            last_net.set(Some((bytes, Instant::now())));
        }
        match system::battery() {
            Some(b) => {
                battery.set_label(&format!("{:.0}%", b.percent));
                charging.set_label(if b.charging { "Plugged in ⚡" } else { "On battery" });
            }
            None => {
                battery.set_label("–");
                charging.set_label("No battery");
            }
        }
        temperature.set_label(&system::temperature().map_or("–".to_owned(), |c| format!("{c:.0}°")));
        if let Some(secs) = system::uptime() {
            let (d, h, m) = (secs / 86_400, secs / 3600 % 24, secs / 60 % 60);
            uptime.set_label(&if d > 0 { format!("{d}d {h}h") } else { format!("{h}h {m}m") });
        }

        // Top apps: diff per-pid CPU ticks, sort, show top 3.
        let procs = system::processes();
        let prev = last_procs.take();
        let mut deltas: Vec<(String, u64)> = procs.iter().filter_map(|p| {
            let before = prev.get(&p.pid)?.1;
            let delta = p.ticks.saturating_sub(before);
            (delta > 0).then(|| (p.name.clone(), delta))
        }).collect();
        deltas.sort_by(|a, b| b.1.cmp(&a.1));
        let total_delta: u64 = deltas.iter().map(|(_, d)| d).sum::<u64>().max(1);
        for (i, (name_label, pct_label)) in top_rows.iter().enumerate() {
            match deltas.get(i) {
                Some((name, delta)) => {
                    name_label.set_label(name);
                    pct_label.set_label(&format!("{:.0}%", *delta as f64 / total_delta as f64 * 100.0));
                }
                None => {
                    name_label.set_label("");
                    pct_label.set_label("");
                }
            }
        }
        last_procs.set(procs.into_iter().map(|p| (p.pid, (p.name, p.ticks))).collect());

        for graph in &graphs {
            graph.queue_draw();
        }
    });
    grid.upcast()
}

/// Returns (row_box, value_label, sub_label): a compact stat for the
/// merged Power+Device card.
fn inline_stat(label: &str) -> (gtk::Box, gtk::Label, gtk::Label) {
    let value = gtk::Label::builder().xalign(0.0).css_classes(["notch-big"]).build();
    let sub = gtk::Label::builder().label(label).xalign(0.0).css_classes(["notch-muted", "caption"]).build();
    let col = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).build();
    col.append(&value);
    col.append(&sub);
    // When we fill the value, overwrite the sub label with charging/etc.
    (col, value, sub)
}

/// The active connection's name and kind, from NetworkManager, once.
async fn active_connection(name: gtk::Label, kind: gtk::Label) {
    let Ok(process) = gio::Subprocess::newv(
        &["nmcli".as_ref(), "-t".as_ref(), "-f".as_ref(), "NAME,TYPE".as_ref(), "connection".as_ref(), "show".as_ref(), "--active".as_ref()],
        gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE,
    ) else {
        return;
    };
    let Ok((Some(out), _)) = process.communicate_utf8_future(None).await else { return };
    let active = out.lines().filter_map(|l| l.rsplit_once(':')).find(|(_, t)| !matches!(*t, "loopback" | "bridge" | "tun"));
    match active {
        Some((n, t)) => {
            name.set_label(&n.replace("\\:", ":"));
            kind.set_label(match t {
                "802-11-wireless" => "Wi-Fi",
                "802-3-ethernet" => "Ethernet",
                "gsm" | "cdma" => "Mobile broadband",
                "vpn" | "wireguard" => "VPN",
                other => other,
            });
        }
        None => {
            name.set_label("Offline");
            kind.set_label("No active connection");
        }
    }
}

fn size(bytes: u64) -> String {
    glib::format_size(bytes).to_string()
}

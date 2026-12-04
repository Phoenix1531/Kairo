//! System readings from /proc and /sys: CPU, memory, network, battery,
//! temperature and uptime. Disk space comes from GIO in the UI.

use std::path::{Path, PathBuf};

/// Busy and total CPU time since boot, from /proc/stat's first line.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CpuTimes {
    pub busy: u64,
    pub total: u64,
}

impl CpuTimes {
    pub fn read() -> Option<CpuTimes> {
        parse_stat(&std::fs::read_to_string("/proc/stat").ok()?)
    }

    /// Share of time busy between `earlier` and now, 0–1.
    pub fn usage_since(&self, earlier: &CpuTimes) -> f64 {
        let total = self.total.saturating_sub(earlier.total);
        if total == 0 { 0.0 } else { self.busy.saturating_sub(earlier.busy) as f64 / total as f64 }
    }
}

fn parse_stat(text: &str) -> Option<CpuTimes> {
    let line = text.lines().find(|l| l.starts_with("cpu "))?;
    let fields: Vec<u64> = line.split_whitespace().skip(1).filter_map(|f| f.parse().ok()).collect();
    // user nice system idle iowait irq softirq steal (guest is inside user).
    let total: u64 = fields.iter().take(8).sum();
    let idle = fields.get(3)? + fields.get(4).copied().unwrap_or(0);
    Some(CpuTimes { busy: total - idle, total })
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Memory {
    pub total: u64,
    pub available: u64,
    pub swap_total: u64,
    pub swap_free: u64,
}

impl Memory {
    pub fn read() -> Option<Memory> {
        parse_meminfo(&std::fs::read_to_string("/proc/meminfo").ok()?)
    }

    pub fn used(&self) -> u64 {
        self.total.saturating_sub(self.available)
    }
}

fn parse_meminfo(text: &str) -> Option<Memory> {
    let get = |key: &str| -> Option<u64> {
        let line = text.lines().find(|l| l.starts_with(key) && l[key.len()..].starts_with(':'))?;
        let kib: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
        Some(kib * 1024)
    };
    Some(Memory {
        total: get("MemTotal")?,
        available: get("MemAvailable")?,
        swap_total: get("SwapTotal").unwrap_or(0),
        swap_free: get("SwapFree").unwrap_or(0),
    })
}

/// Bytes received and sent since boot, over every interface but loopback.
pub fn network_bytes() -> Option<(u64, u64)> {
    parse_net_dev(&std::fs::read_to_string("/proc/net/dev").ok()?)
}

fn parse_net_dev(text: &str) -> Option<(u64, u64)> {
    let mut rx = 0;
    let mut tx = 0;
    for line in text.lines().skip(2) {
        let (name, rest) = line.split_once(':')?;
        if name.trim() == "lo" {
            continue;
        }
        let fields: Vec<u64> = rest.split_whitespace().filter_map(|f| f.parse().ok()).collect();
        rx += fields.first().copied().unwrap_or(0);
        tx += fields.get(8).copied().unwrap_or(0);
    }
    Some((rx, tx))
}

/// Seconds since boot.
pub fn uptime() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/uptime").ok()?;
    text.split_whitespace().next()?.parse::<f64>().ok().map(|s| s as u64)
}

/// The hottest CPU-ish sensor, in °C.
pub fn temperature() -> Option<f64> {
    let mut best: Option<f64> = None;
    for entry in std::fs::read_dir("/sys/class/thermal").ok()?.flatten() {
        let dir = entry.path();
        let kind = std::fs::read_to_string(dir.join("type")).unwrap_or_default();
        if !["x86_pkg_temp", "cpu", "acpitz", "k10temp", "coretemp"].iter().any(|k| kind.trim().starts_with(k)) {
            continue;
        }
        if let Some(c) = read_number(&dir.join("temp")).map(|m| m as f64 / 1000.0) {
            best = Some(best.map_or(c, |b: f64| b.max(c)));
        }
    }
    best
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Battery {
    pub percent: f64,
    pub charging: bool,
}

/// The first battery; `charging` means plugged in: worn batteries can say
/// "Discharging" while on mains power.
pub fn battery() -> Option<Battery> {
    let supplies: Vec<PathBuf> = std::fs::read_dir("/sys/class/power_supply").ok()?.flatten().map(|e| e.path()).collect();
    let kind = |dir: &Path| std::fs::read_to_string(dir.join("type")).unwrap_or_default().trim().to_owned();
    let mains = supplies.iter().any(|d| kind(d) == "Mains" && read_number(&d.join("online")) == Some(1));
    let dir = supplies.iter().find(|d| kind(d) == "Battery")?;
    let percent = read_number(&dir.join("capacity"))? as f64;
    let status = std::fs::read_to_string(dir.join("status")).unwrap_or_default();
    Some(Battery { percent, charging: mains || matches!(status.trim(), "Charging" | "Full") })
}

fn read_number(path: &Path) -> Option<i64> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

/// One running process: command name and its total CPU ticks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Process {
    pub pid: u32,
    pub name: String,
    pub ticks: u64,
}

/// All running processes with their total CPU ticks. Call twice a second
/// apart and diff per-pid `ticks` to get the usage share.
pub fn processes() -> Vec<Process> {
    let Ok(entries) = std::fs::read_dir("/proc") else { return Vec::new() };
    let mut out = Vec::with_capacity(256);
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid) = name.to_str().and_then(|s| s.parse::<u32>().ok()) else { continue };
        let Ok(stat) = std::fs::read_to_string(entry.path().join("stat")) else { continue };
        if let Some(p) = parse_proc_stat(pid, &stat) {
            out.push(p);
        }
    }
    out
}

/// Parses `/proc/<pid>/stat`. Comm is in parens and may contain spaces.
fn parse_proc_stat(pid: u32, stat: &str) -> Option<Process> {
    let open = stat.find('(')?;
    let close = stat.rfind(')')?;
    let name = stat[open + 1..close].to_owned();
    // After comm, fields 3..=52 (0-indexed 2..); utime=13 (idx 11), stime=14 (idx 12).
    let after: Vec<&str> = stat[close + 1..].split_whitespace().collect();
    let utime: u64 = after.get(11)?.parse().ok()?;
    let stime: u64 = after.get(12)?.parse().ok()?;
    Some(Process { pid, name, ticks: utime + stime })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proc_files() {
        let a = parse_stat("cpu  100 0 50 800 50 0 0 0 0 0\ncpu0 1 2 3").unwrap();
        let b = parse_stat("cpu  150 0 100 850 50 0 0 0 0 0\n").unwrap();
        assert_eq!(a, CpuTimes { busy: 150, total: 1000 });
        assert!((b.usage_since(&a) - 100.0 / 150.0).abs() < 1e-9);

        let m = parse_meminfo("MemTotal: 1000 kB\nMemFree: 100 kB\nMemAvailable: 400 kB\nSwapTotal: 0 kB\n").unwrap();
        assert_eq!((m.total, m.used()), (1_024_000, 614_400));

        let net = "Inter-|...\n face |...\n    lo: 999 1 0 0 0 0 0 0 999 1 0 0 0 0 0 0\n  wlp2s0: 500 3 0 0 0 0 0 0 70 2 0 0 0 0 0 0\n";
        assert_eq!(parse_net_dev(net), Some((500, 70)));
        // The real files on this machine parse.
        assert!(CpuTimes::read().is_some() && Memory::read().is_some() && uptime().is_some());
    }

    #[test]
    fn parses_proc_stat_with_parens_in_name() {
        // Real-world-ish: a browser renderer with spaces and a paren in comm.
        let stat = "1234 (chrome (type=renderer)) R 1 1234 1234 0 -1 4194560 0 0 0 0 42 7 0 0 20 0";
        let p = parse_proc_stat(1234, stat).unwrap();
        assert_eq!(p.name, "chrome (type=renderer)");
        assert_eq!(p.ticks, 49);
    }
}

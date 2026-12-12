//! Kairo Cat's system awareness: turns periodic readings of the battery, CPU
//! load, temperature and connectivity into a few events for the cat to react
//! to. Events fire on a change (never again just because a condition holds),
//! each at most once per cooldown; a reading that isn't available is skipped.

/// One reading. `None` means unknown, and is ignored.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Sample {
    pub battery: Option<(f64, bool)>,
    /// CPU use since the previous sample, 0.0 to 1.0.
    pub cpu: Option<f64>,
    /// The hottest CPU sensor, in °C.
    pub temperature: Option<f64>,
    pub online: Option<bool>,
}

const BATTERY_LOW: f64 = 20.0;
const BATTERY_CRITICAL: f64 = 7.0;
const CPU_HIGH: f64 = 0.85;
const TEMPERATURE_HIGH: f64 = 85.0;
/// Samples in a row a load or heat must last, so a spike isn't an event.
const SUSTAINED: u32 = 2;
const COOLDOWN_S: i64 = 20 * 60;
const CRITICAL_COOLDOWN_S: i64 = 5 * 60;

#[derive(Debug, Default)]
pub struct Watch {
    low: bool,
    critical: bool,
    charging: Option<bool>,
    hot_cpu: u32,
    hot: u32,
    online: Option<bool>,
    last: Vec<(&'static str, i64)>,
}

impl Watch {
    /// The events this sample brings, at Unix time `now`.
    pub fn observe(&mut self, s: Sample, now: i64) -> Vec<&'static str> {
        let mut events = Vec::new();
        if let Some((percent, charging)) = s.battery {
            let critical = !charging && percent <= BATTERY_CRITICAL;
            let low = !charging && percent <= BATTERY_LOW;
            if critical && !self.critical {
                events.push("battery-critical");
            } else if low && !self.low {
                events.push("battery-low");
            }
            if charging && self.charging == Some(false) {
                events.push("charging");
            }
            (self.critical, self.low, self.charging) = (critical, low, Some(charging));
        }
        if let Some(cpu) = s.cpu {
            self.hot_cpu = if cpu > CPU_HIGH { self.hot_cpu + 1 } else { 0 };
            if self.hot_cpu == SUSTAINED {
                events.push("cpu-high");
            }
        }
        if let Some(t) = s.temperature {
            self.hot = if t > TEMPERATURE_HIGH { self.hot + 1 } else { 0 };
            if self.hot == SUSTAINED {
                events.push("temperature-high");
            }
        }
        if let Some(online) = s.online {
            match (self.online, online) {
                (Some(true), false) => events.push("offline"),
                (Some(false), true) => events.push("online"),
                _ => {}
            }
            self.online = Some(online);
        }
        events.retain(|e| {
            let cooldown = if *e == "battery-critical" { CRITICAL_COOLDOWN_S } else { COOLDOWN_S };
            let due = self.last.iter().find(|(n, _)| n == e).is_none_or(|(_, at)| now - at >= cooldown);
            if due {
                self.last.retain(|(n, _)| n != e);
                self.last.push((e, now));
            }
            due
        });
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn battery(percent: f64, charging: bool) -> Sample {
        Sample { battery: Some((percent, charging)), ..Sample::default() }
    }

    #[test]
    fn battery_events_fire_on_change_only() {
        let mut w = Watch::default();
        assert!(w.observe(battery(50.0, false), 0).is_empty());
        assert_eq!(w.observe(battery(19.0, false), 30), ["battery-low"]);
        // Still low: nothing more.
        assert!(w.observe(battery(18.0, false), 60).is_empty());
        assert_eq!(w.observe(battery(6.0, false), 90), ["battery-critical"]);
        assert_eq!(w.observe(battery(6.0, true), 120), ["charging"]);
        // Unplugged and plugged again within the cooldown: no second "charging".
        w.observe(battery(6.0, false), 150);
        assert!(w.observe(battery(7.0, true), 180).is_empty());
        w.observe(battery(7.0, false), 210);
        assert_eq!(w.observe(battery(7.0, true), 210 + COOLDOWN_S), ["charging"]);
    }

    #[test]
    fn load_and_heat_must_last() {
        let mut w = Watch::default();
        let cpu = |c| Sample { cpu: Some(c), temperature: Some(90.0), ..Sample::default() };
        assert!(w.observe(cpu(0.95), 0).is_empty());
        assert_eq!(w.observe(cpu(0.95), 30), ["cpu-high", "temperature-high"]);
        assert!(w.observe(cpu(0.95), 60).is_empty());
        // A dip resets it, and the cooldown holds the repeat back.
        w.observe(Sample { cpu: Some(0.1), ..Sample::default() }, 90);
        w.observe(cpu(0.95), 120);
        assert_eq!(w.observe(cpu(0.95), 150), Vec::<&str>::new());
    }

    #[test]
    fn connectivity_and_unknowns() {
        let mut w = Watch::default();
        let net = |o| Sample { online: Some(o), ..Sample::default() };
        // The first reading only sets the baseline.
        assert!(w.observe(net(false), 0).is_empty());
        assert_eq!(w.observe(net(true), 30), ["online"]);
        assert_eq!(w.observe(net(false), 60), ["offline"]);
        // Nothing known: nothing happens, and the state is kept.
        assert!(w.observe(Sample::default(), 90).is_empty());
        assert!(w.observe(net(false), 120).is_empty());
    }
}

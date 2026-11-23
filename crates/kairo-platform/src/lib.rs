//! Works out what desktop Kairo is running on and how each capability can be
//! provided there. This encodes the matrix in docs/PLAN.md §1; backends that
//! actually implement the capabilities will live alongside it.

pub mod capture;
pub mod gnome_extension;
pub mod paste;

use std::fmt;

use kairo_core::Capability;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionKind {
    Wayland,
    X11,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compositor {
    Gnome,
    Kde,
    Sway,
    Hyprland,
    Cosmic,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub kind: SessionKind,
    pub compositor: Compositor,
    /// Raw `XDG_CURRENT_DESKTOP`, kept for `kairo doctor` output.
    pub desktop: String,
}

impl Session {
    pub fn detect() -> Self {
        Self::detect_from(|key| std::env::var(key).ok())
    }

    /// Detection over an arbitrary environment lookup, so it can be tested.
    pub fn detect_from(env: impl Fn(&str) -> Option<String>) -> Self {
        let set = |key: &str| env(key).is_some_and(|v| !v.is_empty());
        let kind = match env("XDG_SESSION_TYPE").as_deref() {
            Some("wayland") => SessionKind::Wayland,
            Some("x11") => SessionKind::X11,
            _ if set("WAYLAND_DISPLAY") => SessionKind::Wayland,
            _ if set("DISPLAY") => SessionKind::X11,
            _ => SessionKind::Unknown,
        };

        let desktop = env("XDG_CURRENT_DESKTOP").unwrap_or_default();
        // XDG_CURRENT_DESKTOP is a colon-separated list, e.g. "ubuntu:GNOME".
        let has = |name: &str| desktop.split(':').any(|d| d.eq_ignore_ascii_case(name));
        let compositor = if set("HYPRLAND_INSTANCE_SIGNATURE") {
            Compositor::Hyprland
        } else if set("SWAYSOCK") {
            Compositor::Sway
        } else if has("GNOME") {
            Compositor::Gnome
        } else if has("KDE") {
            Compositor::Kde
        } else if has("COSMIC") {
            Compositor::Cosmic
        } else {
            Compositor::Other
        };

        Self {
            kind,
            compositor,
            desktop,
        }
    }

    /// How `cap` can be provided on this session, given what portals exist.
    pub fn support(&self, cap: Capability, portals: &Portals) -> Support {
        use Capability::*;
        use Compositor::*;
        use Support::*;

        if self.kind == SessionKind::X11 {
            return match cap {
                GlobalShortcuts => Native("XGrabKey"),
                ScreenCapture => Native("XShm"),
                ClipboardWatch => Native("XFixes"),
                InputInjection => Native("XTest"),
                WindowControl => Native("EWMH"),
                InhibitSleep => Native("logind"),
                ScreenEffects => Unsupported("not built for X11 yet"),
            };
        }
        if self.kind == SessionKind::Unknown {
            return Unsupported("no graphical session detected");
        }

        let wlroots = matches!(self.compositor, Sway | Hyprland);
        match cap {
            GlobalShortcuts if portals.global_shortcuts => Native("GlobalShortcuts portal"),
            GlobalShortcuts if wlroots => {
                Fallback("bind `kairo trigger <utility>` in your compositor config")
            }
            GlobalShortcuts => {
                Fallback("bind `kairo trigger <utility>` in your desktop's keyboard settings")
            }

            ScreenCapture if wlroots => Native("ext-image-copy-capture"),
            ScreenCapture if portals.screenshot => Native("Screenshot portal"),
            ScreenCapture => Unsupported("no Screenshot portal available"),

            ClipboardWatch if self.compositor == Gnome => Extension("Kairo GNOME Shell extension"),
            ClipboardWatch if self.compositor == Other => Unsupported("needs ext-data-control"),
            ClipboardWatch => Native("ext-data-control"),

            InputInjection if wlroots => Native("virtual-keyboard"),
            InputInjection if portals.remote_desktop => Native("RemoteDesktop portal"),
            InputInjection => Fallback("copy only; paste manually"),

            WindowControl => match self.compositor {
                Gnome => Extension("Kairo GNOME Shell extension"),
                Kde => Extension("Kairo KWin script"),
                Sway => Native("sway IPC"),
                Hyprland => Native("Hyprland IPC"),
                Cosmic | Other => Unsupported("no window-control API"),
            },

            InhibitSleep => Native("logind"),

            ScreenEffects if self.compositor == Gnome => Extension("Kairo GNOME Shell extension"),
            ScreenEffects => Unsupported("not built for this desktop yet"),
        }
    }
}

/// Which xdg-desktop-portal interfaces the session bus exposes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Portals {
    pub global_shortcuts: bool,
    pub screenshot: bool,
    pub remote_desktop: bool,
}

impl Portals {
    /// Probes the portal by reading each interface's `version` property; an
    /// interface that does not exist fails the read.
    pub async fn probe(conn: &zbus::Connection) -> Self {
        async fn has(conn: &zbus::Connection, iface: &'static str) -> bool {
            let Ok(props) = zbus::fdo::PropertiesProxy::builder(conn)
                .destination("org.freedesktop.portal.Desktop")
                .and_then(|b| b.path("/org/freedesktop/portal/desktop"))
                .map(|b| b.cache_properties(zbus::proxy::CacheProperties::No))
            else {
                return false;
            };
            let Ok(props) = props.build().await else {
                return false;
            };
            let Ok(name) = zbus::names::InterfaceName::try_from(iface) else {
                return false;
            };
            props.get(name, "version").await.is_ok()
        }

        Self {
            global_shortcuts: has(conn, "org.freedesktop.portal.GlobalShortcuts").await,
            screenshot: has(conn, "org.freedesktop.portal.Screenshot").await,
            remote_desktop: has(conn, "org.freedesktop.portal.RemoteDesktop").await,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Support {
    /// Provided directly by the session, via the named mechanism.
    Native(&'static str),
    /// Needs a companion extension or script that Kairo ships.
    Extension(&'static str),
    /// Works in a reduced way; the text explains how.
    Fallback(&'static str),
    Unsupported(&'static str),
}

impl Support {
    pub fn is_usable(self) -> bool {
        !matches!(self, Support::Unsupported(_))
    }
}

impl fmt::Display for Support {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Support::Native(how) => write!(f, "yes ({how})"),
            Support::Extension(what) => write!(f, "with {what}"),
            Support::Fallback(how) => write!(f, "limited: {how}"),
            Support::Unsupported(why) => write!(f, "no: {why}"),
        }
    }
}

impl fmt::Display for Compositor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Compositor::Gnome => "GNOME",
            Compositor::Kde => "KDE Plasma",
            Compositor::Sway => "Sway",
            Compositor::Hyprland => "Hyprland",
            Compositor::Cosmic => "COSMIC",
            Compositor::Other => "other",
        })
    }
}

impl fmt::Display for SessionKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            SessionKind::Wayland => "Wayland",
            SessionKind::X11 => "X11",
            SessionKind::Unknown => "unknown",
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(vars: &[(&str, &str)]) -> Session {
        Session::detect_from(|key| {
            vars.iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| v.to_string())
        })
    }

    #[test]
    fn detects_ubuntu_gnome_wayland() {
        let s = session(&[
            ("XDG_SESSION_TYPE", "wayland"),
            ("XDG_CURRENT_DESKTOP", "ubuntu:GNOME"),
        ]);
        assert_eq!(s.kind, SessionKind::Wayland);
        assert_eq!(s.compositor, Compositor::Gnome);
    }

    #[test]
    fn sway_socket_wins_over_desktop_name() {
        let s = session(&[
            ("WAYLAND_DISPLAY", "wayland-1"),
            ("SWAYSOCK", "/run/sway.sock"),
        ]);
        assert_eq!(s.kind, SessionKind::Wayland);
        assert_eq!(s.compositor, Compositor::Sway);
    }

    #[test]
    fn falls_back_to_display_for_x11() {
        assert_eq!(session(&[("DISPLAY", ":0")]).kind, SessionKind::X11);
        assert_eq!(session(&[]).kind, SessionKind::Unknown);
    }

    #[test]
    fn gnome_46_uses_shortcut_fallback_and_extension() {
        let s = session(&[
            ("XDG_SESSION_TYPE", "wayland"),
            ("XDG_CURRENT_DESKTOP", "GNOME"),
        ]);
        let portals = Portals {
            global_shortcuts: false,
            screenshot: true,
            remote_desktop: true,
        };
        assert!(matches!(
            s.support(Capability::GlobalShortcuts, &portals),
            Support::Fallback(_)
        ));
        assert!(matches!(
            s.support(Capability::ClipboardWatch, &portals),
            Support::Extension(_)
        ));
        assert!(matches!(
            s.support(Capability::ScreenCapture, &portals),
            Support::Native(_)
        ));
    }

    #[test]
    fn x11_supports_everything_natively_but_screen_effects() {
        let s = session(&[("XDG_SESSION_TYPE", "x11")]);
        for cap in Capability::ALL {
            let support = s.support(cap, &Portals::default());
            if cap == Capability::ScreenEffects {
                // Not built for X11 yet.
                assert!(!support.is_usable());
            } else {
                assert!(matches!(support, Support::Native(_)), "{cap:?}");
            }
        }
    }
}

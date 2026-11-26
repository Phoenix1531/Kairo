//! `kairo` — command-line front end.
//!
//! `kairo trigger <utility>` is also the universal shortcut fallback: on
//! desktops without a GlobalShortcuts portal, users bind it in their settings.

use anyhow::Context;
use clap::{Parser, Subcommand};
use kairo_config::Config;
use kairo_core::{Capability, UtilityId};
use kairo_ipc::DaemonProxy;
use kairo_platform::{Portals, Session};

#[derive(Parser)]
#[command(
    name = "kairo",
    version,
    about = "The Linux power toolkit: a lightweight, powerful companion that helps you do more on Linux."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run a utility, e.g. `kairo trigger color-picker`
    Trigger { utility: UtilityId },
    /// List utilities and whether they are enabled
    List,
    /// Show the detected desktop and which capabilities Kairo can use
    Doctor,
    /// Print the config file path
    ConfigPath,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    match Cli::parse().command {
        Command::Trigger { utility } => {
            let token = std::env::var("XDG_ACTIVATION_TOKEN")
                .or_else(|_| std::env::var("DESKTOP_STARTUP_ID"))
                .unwrap_or_default();
            daemon().await?.trigger(utility.as_str(), &token).await?;
        }
        Command::List => {
            for (id, name, enabled) in daemon().await?.list_utilities().await? {
                let state = if enabled { "enabled" } else { "disabled" };
                println!("{id:<16} {name:<24} {state}");
            }
        }
        Command::Doctor => doctor().await?,
        Command::ConfigPath => println!("{}", Config::default_path()?.display()),
    }
    Ok(())
}

async fn daemon() -> anyhow::Result<DaemonProxy<'static>> {
    let conn = zbus::Connection::session()
        .await
        .context("no D-Bus session bus")?;
    let proxy = DaemonProxy::new(&conn).await?;
    // Fail with a helpful message rather than a raw "ServiceUnknown".
    proxy.version().await.context(
        "kairod is not running; start it with `kairod` or `systemctl --user start kairod`",
    )?;
    Ok(proxy)
}

async fn doctor() -> anyhow::Result<()> {
    let session = Session::detect();
    let conn = zbus::Connection::session().await.ok();
    let portals = match &conn {
        Some(conn) => Portals::probe(conn).await,
        None => Portals::default(),
    };
    let daemon_version = match &conn {
        Some(conn) => match DaemonProxy::new(conn).await {
            Ok(proxy) => proxy.version().await.ok(),
            Err(_) => None,
        },
        None => None,
    };

    println!("Kairo {}", env!("CARGO_PKG_VERSION"));
    println!(
        "Session      {} / {} ({})",
        session.kind, session.compositor, session.desktop
    );
    println!(
        "Session bus  {}",
        if conn.is_some() {
            "connected"
        } else {
            "unavailable"
        }
    );
    println!(
        "Daemon       {}",
        daemon_version.map_or("not running".into(), |v| format!("running ({v})"))
    );
    println!("Config       {}", Config::default_path()?.display());

    println!("\nCapabilities");
    for cap in Capability::ALL {
        println!(
            "  {:<18} {}",
            cap.display_name(),
            session.support(cap, &portals)
        );
    }

    println!("\nUtilities");
    for id in UtilityId::ALL {
        let blocked: Vec<_> = id
            .required_capabilities()
            .iter()
            .filter(|cap| !session.support(**cap, &portals).is_usable())
            .map(|cap| cap.display_name())
            .collect();
        let status = if blocked.is_empty() {
            "available".to_owned()
        } else {
            format!("unavailable (needs {})", blocked.join(", "))
        };
        println!("  {:<24} {status}", id.display_name());
    }
    Ok(())
}

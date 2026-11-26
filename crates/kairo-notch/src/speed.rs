//! Internet speed test against Cloudflare's public speed-test servers
//! (speed.cloudflare.com): latency, then download, then upload. Only runs
//! when asked; nothing is sent but the test data.

use std::io::Read;
use std::time::{Duration, Instant};

const BASE: &str = "https://speed.cloudflare.com";
/// Each direction stops growing its transfers after about this long.
const BUDGET: Duration = Duration::from_secs(8);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Progress {
    /// Round trip in milliseconds.
    Latency(f64),
    /// Megabits per second so far.
    Download(f64),
    Upload(f64),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Result {
    pub latency_ms: f64,
    pub download_mbps: f64,
    pub upload_mbps: f64,
    /// The Cloudflare data centre that answered (an airport code, `BOM`).
    pub server: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("couldn't reach the test server: {0}")]
    Http(#[from] ureq::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

/// Runs the whole test, calling `progress` as numbers come in. Blocks:
/// call it from a worker thread.
pub fn run(mut progress: impl FnMut(Progress)) -> std::result::Result<Result, Error> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .into();
    let mut result = Result::default();

    // Latency: the first request also sets up the connection; skip it.
    let mut times = Vec::new();
    for i in 0..9 {
        let start = Instant::now();
        let response = agent.get(format!("{BASE}/__down?bytes=0")).call()?;
        let elapsed = start.elapsed().as_secs_f64() * 1000.0;
        if i == 0 {
            result.server = response.headers().get("cf-meta-colo").and_then(|v| v.to_str().ok()).map(str::to_owned);
        } else {
            times.push(elapsed);
            progress(Progress::Latency(median(&mut times.clone())));
        }
    }
    result.latency_ms = median(&mut times);

    // Download: bigger and bigger files until the budget is spent.
    let started = Instant::now();
    let (mut bytes, mut busy) = (0u64, Duration::ZERO);
    let mut buffer = vec![0u8; 64 * 1024];
    for size in sizes() {
        let start = Instant::now();
        let mut response = agent.get(format!("{BASE}/__down?bytes={size}")).call()?;
        let mut body = response.body_mut().as_reader();
        let mut last = Instant::now();
        loop {
            let n = body.read(&mut buffer)?;
            if n == 0 {
                break;
            }
            bytes += n as u64;
            if last.elapsed() > Duration::from_millis(200) {
                last = Instant::now();
                progress(Progress::Download(mbps(bytes, busy + start.elapsed())));
            }
        }
        busy += start.elapsed();
        progress(Progress::Download(mbps(bytes, busy)));
        if started.elapsed() > BUDGET {
            break;
        }
    }
    result.download_mbps = mbps(bytes, busy);

    // Upload, the same way.
    let started = Instant::now();
    let (mut bytes, mut busy) = (0u64, Duration::ZERO);
    for size in sizes() {
        let data = vec![0u8; size];
        let start = Instant::now();
        agent.post(format!("{BASE}/__up")).send(&data[..])?;
        busy += start.elapsed();
        bytes += size as u64;
        progress(Progress::Upload(mbps(bytes, busy)));
        if started.elapsed() > BUDGET {
            break;
        }
    }
    result.upload_mbps = mbps(bytes, busy);
    Ok(result)
}

/// Transfer sizes: small first so slow links finish, larger to fill fast ones.
fn sizes() -> [usize; 6] {
    [100_000, 1_000_000, 5_000_000, 10_000_000, 25_000_000, 50_000_000]
}

fn mbps(bytes: u64, time: Duration) -> f64 {
    let secs = time.as_secs_f64();
    if secs <= 0.0 { 0.0 } else { bytes as f64 * 8.0 / secs / 1_000_000.0 }
}

fn median(values: &mut [f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maths() {
        assert_eq!(mbps(1_000_000, Duration::from_secs(1)), 8.0);
        assert_eq!(mbps(5, Duration::ZERO), 0.0);
        assert_eq!(median(&mut [30.0, 10.0, 20.0]), 20.0);
        assert_eq!(median(&mut []), 0.0);
    }

    /// Uses the network: `cargo test -p kairo-notch -- --ignored`.
    #[test]
    #[ignore]
    fn live() {
        let result = run(|p| eprintln!("{p:?}")).unwrap();
        eprintln!("{result:?}");
        assert!(result.latency_ms > 0.0 && result.download_mbps > 0.0 && result.upload_mbps > 0.0);
    }
}

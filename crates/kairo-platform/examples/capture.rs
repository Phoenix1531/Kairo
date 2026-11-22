//! Manual check of the capture backend: `cargo run -p kairo-platform --example capture`.
//! Prints where the portal wrote the screenshot and its size, then deletes it
//! unless `--keep` is passed.

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let started = std::time::Instant::now();
    match kairo_platform::capture::capture_screen().await {
        Ok(path) => {
            let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            println!(
                "captured {} ({bytes} bytes) in {:?}",
                path.display(),
                started.elapsed()
            );
            if std::env::args().any(|a| a == "--keep") {
                return;
            }
            if let Err(e) = std::fs::remove_file(&path) {
                println!("could not delete it: {e}");
            }
        }
        Err(e) => println!("capture failed after {:?}: {e}", started.elapsed()),
    }
}

//! Full-screen capture.
//!
//! On GNOME, Kairo's Shell extension captures directly ([`capture_via_shell`]):
//! no screen flash and none of the portal's second-long delay. Everywhere
//! else, and as the fallback, it's the xdg-desktop-portal Screenshot
//! interface ([`capture_screen`]), which GNOME, KDE and
//! xdg-desktop-portal-wlr all implement. Native X11 and wlroots backends can
//! slot in here later without changing callers.

use std::path::PathBuf;

use ashpd::desktop::ResponseError;
use ashpd::desktop::screenshot::Screenshot;

#[derive(Debug, thiserror::Error)]
pub enum CaptureError {
    #[error("the screenshot was cancelled")]
    Cancelled,
    #[error("screenshot portal failed: {0}")]
    Portal(#[from] ashpd::Error),
    #[error("screenshot portal returned a non-local file: {0}")]
    NotLocal(String),
}

/// Captures every monitor through the GNOME Shell extension. Fails with
/// `ServiceUnknown` or `UnknownMethod` when the extension (or this version of
/// it) isn't running. The caller owns the returned file.
pub async fn capture_via_shell(conn: &zbus::Connection) -> zbus::Result<PathBuf> {
    let path: String = conn
        .call_method(
            Some("dev.kairo.Shell"),
            "/dev/kairo/Shell",
            Some("dev.kairo.Shell1"),
            "Screenshot",
            &(),
        )
        .await?
        .body()
        .deserialize()?;
    Ok(PathBuf::from(path))
}

/// Captures every monitor without user interaction and returns the PNG the
/// portal wrote. The caller owns the file and should delete it once loaded.
pub async fn capture_screen() -> Result<PathBuf, CaptureError> {
    let response = Screenshot::request()
        .interactive(false)
        .modal(false)
        .send()
        .await?
        .response()
        .map_err(|e| match e {
            ashpd::Error::Response(ResponseError::Cancelled) => CaptureError::Cancelled,
            other => CaptureError::Portal(other),
        })?;
    response
        .uri()
        .to_file_path()
        .map_err(|()| CaptureError::NotLocal(response.uri().to_string()))
}

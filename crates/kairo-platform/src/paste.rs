//! Pasting into whichever app has focus.
//!
//! Wayland apps can't send input to each other, so Kairo asks the
//! xdg-desktop-portal RemoteDesktop interface for a keyboard and presses
//! Ctrl+V. The first use shows the desktop's permission dialog; the returned
//! restore token lets later pastes skip it.

use ashpd::desktop::remote_desktop::{DeviceType, KeyState, RemoteDesktop};
use ashpd::desktop::{PersistMode, ResponseError};

const KEY_CONTROL_L: i32 = 0xffe3;
const KEY_V: i32 = 0x76;

#[derive(Debug, thiserror::Error)]
pub enum PasteError {
    #[error("keyboard access was declined")]
    Declined,
    #[error("remote desktop portal failed: {0}")]
    Portal(#[from] ashpd::Error),
}

/// Presses Ctrl+V in the focused window. Returns the restore token to pass
/// next time (it changes on every use).
pub async fn paste(restore_token: Option<&str>) -> Result<Option<String>, PasteError> {
    let declined = |e| match e {
        ashpd::Error::Response(ResponseError::Cancelled) => PasteError::Declined,
        other => PasteError::Portal(other),
    };
    let portal = RemoteDesktop::new().await?;
    let session = portal.create_session().await?;
    portal
        .select_devices(
            &session,
            DeviceType::Keyboard.into(),
            restore_token,
            PersistMode::ExplicitlyRevoked,
        )
        .await?
        .response()
        .map_err(declined)?;
    let devices = portal
        .start(&session, None)
        .await?
        .response()
        .map_err(declined)?;

    let result = async {
        for (key, state) in [
            (KEY_CONTROL_L, KeyState::Pressed),
            (KEY_V, KeyState::Pressed),
            (KEY_V, KeyState::Released),
            (KEY_CONTROL_L, KeyState::Released),
        ] {
            portal.notify_keyboard_keysym(&session, key, state).await?;
        }
        Ok::<_, ashpd::Error>(())
    }
    .await;
    let _ = session.close().await;
    result?;
    Ok(devices.restore_token().map(ToOwned::to_owned))
}

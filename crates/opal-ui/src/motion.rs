//! Whether the system asks for less motion, read once at start. The
//! interface then skips movement (insertion lines, ghosts sliding) and
//! keeps only short fades.

use std::sync::OnceLock;

/// Whether the operating system's "reduce motion" setting is on (macOS
/// Reduce motion, Windows "Animation effects" off, GNOME animations off).
/// When it can't be read, motion stays on.
///
/// Read the first time it's asked and remembered: the pictures ask on
/// every frame and every drag, and on macOS and Linux reading it starts
/// a program.
#[must_use]
pub fn system_reduces_motion() -> bool {
    static REDUCES: OnceLock<bool> = OnceLock::new();
    *REDUCES.get_or_init(read_setting)
}

#[cfg(windows)]
#[allow(unsafe_code, reason = "reads a Win32 system parameter")]
fn read_setting() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };
    use windows::core::BOOL;
    let mut animates = BOOL(1);
    // SAFETY: `animates` is a BOOL that lives across the call, as
    // SPI_GETCLIENTAREAANIMATION asks.
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(std::ptr::from_mut(&mut animates).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    read.is_ok() && !animates.as_bool()
}

#[cfg(not(windows))]
fn read_setting() -> bool {
    let read = |program: &str, args: &[&str]| {
        std::process::Command::new(program)
            .args(args)
            .output()
            .ok()
            .filter(|output| output.status.success())
            .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned())
    };
    if cfg!(target_os = "macos") {
        read(
            "defaults",
            &["read", "com.apple.universalaccess", "reduceMotion"],
        )
        .is_some_and(|value| value == "1")
    } else {
        read(
            "gsettings",
            &["get", "org.gnome.desktop.interface", "enable-animations"],
        )
        .is_some_and(|value| value == "false")
    }
}

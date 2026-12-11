//! A file's real path, written the ordinary way.
//!
//! On Windows, [`std::fs::canonicalize`] gives a "verbatim" path
//! (`\\?\C:\Users\…`, `\\?\UNC\server\share\…`). Those work for Opal's own
//! file access, but people see them in Settings, and other programs read
//! them badly: `PowerPoint` treats one as a web address and refuses to open
//! it ("a security problem occurred"). Opal keeps paths in the ordinary
//! form (`C:\Users\…`, `\\server\share\…`) wherever that means the same
//! file.

use std::io;
use std::path::{Path, PathBuf};

/// `path` with links resolved, as [`std::fs::canonicalize`] gives it, but
/// in the ordinary form where that names the same file.
///
/// # Errors
///
/// When the path does not exist or can't be read.
pub fn real_path(path: &Path) -> io::Result<PathBuf> {
    path.canonicalize()
        .map(|real| PathBuf::from(plain(&real.to_string_lossy())))
}

/// `path` without Windows's verbatim prefix, when the rest is an ordinary
/// path: `\\?\C:\a` becomes `C:\a`, `\\?\UNC\server\share` becomes
/// `\\server\share`. Anything else, such as a verbatim path that needs the
/// prefix (too long, or with a name Windows would otherwise change), is
/// left as it is.
#[must_use]
pub fn plain(path: &str) -> String {
    const MAX_PATH: usize = 260;
    let (rest, unc) = if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
        (rest, true)
    } else if let Some(rest) = path.strip_prefix(r"\\?\") {
        (rest, false)
    } else {
        return path.to_owned();
    };
    let drive = {
        let bytes = rest.as_bytes();
        bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\'
            || bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
    };
    if !unc && !drive {
        return path.to_owned();
    }
    let ordinary = if unc {
        format!(r"\\{rest}")
    } else {
        rest.to_owned()
    };
    // Windows changes these when a path isn't verbatim: names ending in a
    // space or full stop, `.`/`..`, and reserved device names.
    let changed = ordinary
        .split('\\')
        .skip(if unc { 2 } else { 1 })
        .any(|part| {
            let stem = part
                .split('.')
                .next()
                .unwrap_or_default()
                .to_ascii_uppercase();
            part == "."
                || part == ".."
                || part.ends_with(' ')
                || part.ends_with('.')
                || matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
                || (stem.len() == 4
                    && (stem.starts_with("COM") || stem.starts_with("LPT"))
                    && stem.as_bytes()[3].is_ascii_digit())
        });
    if changed || ordinary.len() >= MAX_PATH {
        return path.to_owned();
    }
    ordinary
}

#[cfg(test)]
mod tests {
    use super::plain;

    #[test]
    fn verbatim_drive_paths_become_ordinary() {
        assert_eq!(plain(r"\\?\C:\Users\Op\Library"), r"C:\Users\Op\Library");
        assert_eq!(plain(r"\\?\D:\"), r"D:\");
    }

    #[test]
    fn verbatim_network_paths_become_ordinary() {
        assert_eq!(plain(r"\\?\UNC\church\media\Opal"), r"\\church\media\Opal");
    }

    #[test]
    fn other_paths_are_left_alone() {
        assert_eq!(plain("/Users/op/Library"), "/Users/op/Library");
        assert_eq!(plain(r"C:\Users\Op"), r"C:\Users\Op");
        // Not a drive or a share: the prefix is needed.
        assert_eq!(plain(r"\\?\Volume{1234}\x"), r"\\?\Volume{1234}\x");
        // Names Windows would change without the prefix.
        assert_eq!(plain(r"\\?\C:\a\con.txt"), r"\\?\C:\a\con.txt");
        assert_eq!(plain(r"\\?\C:\a\trailing. "), r"\\?\C:\a\trailing. ");
        let long = format!(r"\\?\C:\{}", "a".repeat(300));
        assert_eq!(plain(&long), long);
    }
}

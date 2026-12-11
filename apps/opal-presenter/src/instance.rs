//! One Opal at a time for files opened from outside: when Opal is started
//! with files to open (a double-click in Explorer or a Linux file manager)
//! and it is already running, the files go to the running Opal, which
//! opens them, and the new one quits.
//!
//! The running Opal listens on a port on 127.0.0.1 that the system
//! chooses, and writes it with a random key to `instance` in the settings
//! folder (readable by this user only). Another Opal sends the key, then
//! one path per line. Without the right key, nothing is opened. On macOS
//! the Finder sends the running app an Apple event instead; this works
//! there too, for files given on the command line.

use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use opal_ui::open_documents::Inbox;

/// The file the running Opal writes where it listens to.
const FILE: &str = "instance";

/// Sends `files` to the Opal already running, if there is one. True when
/// it took them.
pub fn hand_over(dir: &Path, files: &[PathBuf]) -> bool {
    let Ok(text) = std::fs::read_to_string(dir.join(FILE)) else {
        return false;
    };
    let mut lines = text.lines();
    let (Some(port), Some(key)) = (lines.next(), lines.next()) else {
        return false;
    };
    let Ok(port) = port.trim().parse::<u16>() else {
        return false;
    };
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let Ok(mut stream) = TcpStream::connect_timeout(&address, Duration::from_millis(500)) else {
        return false;
    };
    let mut message = format!("{}\n", key.trim());
    for file in files {
        let absolute = std::path::absolute(file).unwrap_or_else(|_| file.clone());
        message.push_str(&absolute.to_string_lossy());
        message.push('\n');
    }
    if stream.write_all(message.as_bytes()).is_err() {
        return false;
    }
    let _ = stream.shutdown(std::net::Shutdown::Write);
    // The running Opal answers "ok" once it has them.
    let mut answer = String::new();
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    BufReader::new(stream).read_line(&mut answer).is_ok() && answer.trim() == "ok"
}

/// Listens for files sent by later launches, adding them to `inbox`.
/// Returns what removes the file when Opal quits.
pub fn listen(dir: &Path, inbox: Inbox) -> Option<Listening> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).ok()?;
    let port = listener.local_addr().ok()?.port();
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).ok()?;
    let key: String = bytes.iter().fold(String::new(), |mut key, b| {
        use std::fmt::Write as _;
        let _ = write!(key, "{b:02x}");
        key
    });
    let file = dir.join(FILE);
    std::fs::create_dir_all(dir).ok()?;
    write_private(&file, &format!("{port}\n{key}\n")).ok()?;
    std::thread::Builder::new()
        .name("opal-instance".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                receive(stream, &key, &inbox);
            }
        })
        .ok()?;
    Some(Listening { file })
}

/// Reads one launch's files, if its key is right.
fn receive(stream: TcpStream, key: &str, inbox: &Inbox) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let Ok(mut reply) = stream.try_clone() else {
        return;
    };
    let mut lines = BufReader::new(stream).lines();
    if lines.next().and_then(Result::ok).as_deref() != Some(key) {
        return;
    }
    let files: Vec<PathBuf> = lines
        .map_while(Result::ok)
        .filter(|line| !line.is_empty())
        .map(PathBuf::from)
        .collect();
    inbox.push(files);
    let _ = reply.write_all(b"ok\n");
}

/// Writes `text` to `path` so only this user can read it.
fn write_private(path: &Path, text: &str) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)?.write_all(text.as_bytes())
}

/// The running Opal's note of where it listens; removed when dropped.
pub struct Listening {
    file: PathBuf,
}

impl Drop for Listening {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_launch_hands_its_files_to_the_first() {
        let dir = std::env::temp_dir().join(format!("opal-instance-{}", std::process::id()));
        let inbox = Inbox::default();
        assert!(!hand_over(&dir, &[PathBuf::from("/a/Sunday.opal-service")]));
        let listening = listen(&dir, inbox.clone()).unwrap();
        let files = [
            PathBuf::from("/a/Sunday.opal-service"),
            PathBuf::from("/b/Hymns.opal-pack"),
        ];
        assert!(hand_over(&dir, &files));
        // Sent whole (on Windows, with the current drive).
        let whole: Vec<PathBuf> = files
            .iter()
            .map(|file| std::path::absolute(file).unwrap())
            .collect();
        assert_eq!(inbox.take(), whole);
        // The wrong key opens nothing.
        let port: u16 = std::fs::read_to_string(dir.join(FILE))
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        stream.write_all(b"guess\n/c/x.opal\n").unwrap();
        drop(stream);
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(inbox.take(), Vec::<PathBuf>::new());
        drop(listening);
        assert!(!dir.join(FILE).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

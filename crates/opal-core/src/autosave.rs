//! Keeping the open service safe: while it has unsaved changes it is
//! written to the autosave folder, a moment after each change, and a
//! service found there at start is opened again, marked as recovered.
//! Saving the service (or opening another) removes the copy.

use std::path::{Path, PathBuf};
use std::time::Duration;

use opal_api::{Event, EventRecord};
use opal_model::Item;
use tokio::sync::{broadcast, mpsc, oneshot};

use crate::actor::Message;
use crate::state::State;

/// The file the open service is kept in.
const FILE: &str = "service.opal";

/// Beside it, the service's own file (if it has one) and whether that was
/// saved without its media: `{"path": …, "withoutMedia": …}`.
const SOURCE: &str = "service-file.json";

/// How long to wait after a change before writing, so typing is one write.
const SETTLE: Duration = Duration::from_millis(800);

/// The service kept in `dir`, if there is a readable one, and its own
/// file.
pub(crate) fn recover(dir: &Path) -> Option<(Item, Option<(String, bool)>)> {
    let bytes = std::fs::read(dir.join(FILE)).ok()?;
    let item = Item::from_slice(&bytes).ok()?.item;
    let source = std::fs::read(dir.join(SOURCE))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .and_then(|value| {
            let path = value.get("path")?.as_str()?.to_owned();
            let without = value
                .get("withoutMedia")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false);
            Some((path, without))
        });
    (item.kind() == opal_model::Kind::Service).then_some((item, source))
}

/// Removes the service kept in `dir`, so it isn't recovered.
pub(crate) fn forget(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(FILE));
    let _ = std::fs::remove_file(dir.join(SOURCE));
}

/// Follows the core's events and keeps the open service in `dir` while it
/// has unsaved changes. Stops when the core stops.
pub(crate) async fn run(
    dir: PathBuf,
    requests: mpsc::WeakSender<Message>,
    mut events: broadcast::Receiver<EventRecord>,
) {
    loop {
        let saved = match events.recv().await {
            Ok(EventRecord {
                event: Event::ServiceChanged { id, saved },
                ..
            }) => id.is_none() || saved,
            Ok(_) => continue,
            // Missed events: check the service as it is now.
            Err(broadcast::error::RecvError::Lagged(_)) => false,
            Err(broadcast::error::RecvError::Closed) => return,
        };
        if saved {
            let _ = std::fs::remove_file(dir.join(FILE));
            continue;
        }
        // Let a burst of changes settle, then write what is open then.
        tokio::time::sleep(SETTLE).await;
        let Some(requests) = requests.upgrade() else {
            return;
        };
        let (reply, response) = oneshot::channel();
        let read = Message::Read(Box::new(move |state: &State| {
            let _ = reply.send(state.unsaved_service());
        }));
        if requests.send(read).await.is_err() {
            return;
        }
        drop(requests);
        match response.await {
            Ok(Some((service, source))) => {
                if let Err(error) = write(&dir, &service, source.as_ref()) {
                    eprintln!("[opal-core] the service could not be kept safe: {error}");
                }
            }
            Ok(None) => {
                let _ = std::fs::remove_file(dir.join(FILE));
            }
            Err(_) => return,
        }
    }
}

/// Writes `service` to a temporary file beside the kept one, then renames it
/// over, so a crash mid-write never leaves half a file.
fn write(dir: &Path, service: &Item, source: Option<&(String, bool)>) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    match source {
        Some((path, without)) => {
            let json = serde_json::json!({ "path": path, "withoutMedia": without });
            std::fs::write(dir.join(SOURCE), json.to_string())?;
        }
        None => {
            let _ = std::fs::remove_file(dir.join(SOURCE));
        }
    }
    let temp = dir.join(format!("{FILE}.tmp"));
    std::fs::write(&temp, service.to_canonical_bytes())?;
    std::fs::rename(&temp, dir.join(FILE))
}

//! OBS control and CCLI usage reporting.
//!
//! [`Obs`] talks to OBS through obs-websocket 5 (OBS 28 and later: Tools ›
//! WebSocket Server Settings) and is the core's [`ObsPort`]. [`follow`]
//! keeps OBS in step with the live output, as this computer's settings
//! say (`settings.set_obs_scene`, `settings.set_obs_text_source`):
//!
//! - when something goes live, OBS switches to the scene chosen for that
//!   kind of thing (a song, a Bible passage, slides, media, a presentation);
//! - while the output is blanked, OBS shows the scene chosen for blanking,
//!   and switches back when it is unblanked;
//! - a text source in OBS shows the live slide's words (and nothing while
//!   blanked), for a lower third on the stream.
//!
//! The connection is made when it is first needed and made again after it
//! drops. Nothing here holds up the live output: OBS is told after the
//! fact, and a slow or missing OBS only shows as a problem in `obs.state`.
//!
//! The CCLI usage log lives in the core (it follows the live item too).

use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use opal_api::{ApiError, Event, GetSettings, ObsMoment, ObsSettings, ObsState};
use opal_core::CoreHandle;
use opal_core::items::ItemSlides;
use opal_core::ports::{BoxFuture, ObsConnection, ObsPort};
use opal_model::Body;

/// How long connecting may take.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
/// How long one request may take.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(3);
/// obs-websocket's usual port.
const DEFAULT_PORT: u16 = 4455;

/// The host and port of an address written `host:port`, `host`, or with
/// `ws://` in front.
fn host_port(address: &str) -> Option<(String, u16)> {
    let address = address.trim();
    let address = address
        .strip_prefix("ws://")
        .or_else(|| address.strip_prefix("wss://"))
        .unwrap_or(address)
        .trim_end_matches('/');
    if address.is_empty() {
        return None;
    }
    // An IPv6 address in brackets keeps its colons.
    if let Some(rest) = address.strip_prefix('[') {
        let (host, after) = rest.split_once(']')?;
        let port = match after.strip_prefix(':') {
            Some(port) => port.parse().ok()?,
            None if after.is_empty() => DEFAULT_PORT,
            None => return None,
        };
        return Some((host.to_owned(), port));
    }
    match address.rsplit_once(':') {
        Some((host, port)) if !host.contains(':') => Some((host.to_owned(), port.parse().ok()?)),
        Some(_) => None,
        None => Some((address.to_owned(), DEFAULT_PORT)),
    }
}

/// OBS, through obs-websocket. One connection, shared by the core's
/// commands and [`follow`].
#[derive(Default)]
pub struct Obs {
    client: tokio::sync::Mutex<Option<(ObsConnection, obws::Client)>>,
    /// The last thing that went wrong, for `obs.state`.
    problem: Mutex<Option<String>>,
}

impl std::fmt::Debug for Obs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Obs").finish_non_exhaustive()
    }
}

impl Obs {
    /// Not connected; the connection is made when first needed.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    fn note(&self, problem: Option<String>) {
        *self.problem.lock().unwrap_or_else(PoisonError::into_inner) = problem;
    }

    /// Runs `request` on the connection to `connection`, connecting first
    /// if needed. A failure drops the connection, so the next request
    /// connects again.
    async fn request<T>(
        &self,
        connection: &ObsConnection,
        request: impl AsyncFnOnce(&obws::Client) -> Result<T, obws::error::Error>,
    ) -> Result<T, String> {
        let mut client = self.client.lock().await;
        if client.as_ref().is_some_and(|(made, _)| made != connection) {
            *client = None;
        }
        if client.is_none() {
            let (host, port) = host_port(&connection.address)
                .ok_or_else(|| format!("`{}` is not an address", connection.address))?;
            let connected = tokio::time::timeout(
                CONNECT_TIMEOUT,
                obws::Client::connect(host, port, connection.password.as_deref()),
            )
            .await;
            match connected {
                Ok(Ok(made)) => *client = Some((connection.clone(), made)),
                Ok(Err(error)) => {
                    let problem = error.to_string();
                    self.note(Some(problem.clone()));
                    return Err(problem);
                }
                Err(_) => {
                    let problem = "OBS did not answer".to_owned();
                    self.note(Some(problem.clone()));
                    return Err(problem);
                }
            }
        }
        let Some((_, made)) = client.as_ref() else {
            return Err("not connected".into());
        };
        match tokio::time::timeout(REQUEST_TIMEOUT, request(made)).await {
            Ok(Ok(answer)) => {
                self.note(None);
                Ok(answer)
            }
            Ok(Err(error)) => {
                *client = None;
                let problem = error.to_string();
                self.note(Some(problem.clone()));
                Err(problem)
            }
            Err(_) => {
                *client = None;
                let problem = "OBS did not answer".to_owned();
                self.note(Some(problem.clone()));
                Err(problem)
            }
        }
    }

    /// Switches OBS to `scene`.
    async fn switch(&self, connection: &ObsConnection, scene: &str) -> Result<(), String> {
        self.request(connection, async |client| {
            client.scenes().set_current_program_scene(scene).await
        })
        .await
    }

    /// Puts `text` in the text source `source`.
    async fn set_text(
        &self,
        connection: &ObsConnection,
        source: &str,
        text: &str,
    ) -> Result<(), String> {
        let settings = serde_json::json!({ "text": text });
        self.request(connection, async |client| {
            client
                .inputs()
                .set_settings(obws::requests::inputs::SetSettings {
                    input: source.into(),
                    settings: &settings,
                    overlay: Some(true),
                })
                .await
        })
        .await
    }
}

impl ObsPort for Obs {
    fn switch_scene(
        &self,
        connection: ObsConnection,
        scene: String,
    ) -> BoxFuture<'_, Result<(), ApiError>> {
        Box::pin(async move {
            self.switch(&connection, &scene)
                .await
                .map_err(|problem| ApiError::ObsUnavailable { problem })
        })
    }

    fn state(&self, connection: Option<ObsConnection>) -> BoxFuture<'_, ObsState> {
        Box::pin(async move {
            let Some(connection) = connection else {
                return ObsState::default();
            };
            let listed = self
                .request(&connection, async |client| client.scenes().list().await)
                .await;
            match listed {
                Ok(list) => {
                    let mut scenes = list.scenes;
                    // OBS lists scenes bottom first; show them as OBS does.
                    scenes.sort_by_key(|scene| std::cmp::Reverse(scene.index));
                    ObsState {
                        connected: true,
                        scenes: scenes.into_iter().map(|scene| scene.id.name).collect(),
                        current: list.current_program_scene.map(|scene| scene.name),
                        problem: None,
                    }
                }
                Err(problem) => ObsState {
                    connected: false,
                    scenes: Vec::new(),
                    current: None,
                    problem: Some(problem),
                },
            }
        })
    }
}

/// What kind of thing is live, for choosing a scene.
#[must_use]
pub fn moment_of(item: &Option<Arc<ItemSlides>>) -> ObsMoment {
    let Some(item) = item else {
        // Slides typed or pasted in.
        return ObsMoment::Slides;
    };
    if item.info.path.starts_with("bible:") {
        return ObsMoment::Scripture;
    }
    match &item.item.body {
        Body::Song { .. } => ObsMoment::Song,
        Body::Media { .. } | Body::Camera { .. } => ObsMoment::Media,
        Body::Presentation { .. } | Body::Web { .. } => ObsMoment::Presentation,
        _ => ObsMoment::Slides,
    }
}

/// What the live output is doing, as far as OBS cares.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Live {
    /// What kind of thing is live; `None` before anything has been.
    pub moment: Option<ObsMoment>,
    /// Whether the output is blanked.
    pub blank: bool,
    /// The live slide's words.
    pub text: String,
}

/// Something to tell OBS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    /// Switch to this scene.
    Scene(String),
    /// Put these words in the text source.
    Text(String),
}

/// What to tell OBS when the live output goes from `before` to `after`.
#[must_use]
pub fn actions(settings: &ObsSettings, before: &Live, after: &Live) -> Vec<Action> {
    let scene_for = |live: &Live| {
        let moment = if live.blank {
            Some(ObsMoment::Blank)
        } else {
            live.moment
        };
        moment.and_then(|moment| settings.scenes.get(&moment).cloned())
    };
    let mut out = Vec::new();
    let scene = scene_for(after);
    if let Some(scene) = scene
        && (scene_for(before).as_ref() != Some(&scene)
            || before.moment != after.moment
            || before.blank != after.blank)
    {
        out.push(Action::Scene(scene));
    }
    if settings.text_source.is_some() {
        let shown = |live: &Live| {
            if live.blank {
                String::new()
            } else {
                live.text.clone()
            }
        };
        if shown(before) != shown(after) {
            out.push(Action::Text(shown(after)));
        }
    }
    out
}

/// Keeps OBS in step with the live output until the core stops.
pub async fn follow(core: CoreHandle, obs: Arc<Obs>) {
    let mut events = core.subscribe();
    let item = core.live_item();
    let mut live = Live::default();
    loop {
        let event = match events.recv().await {
            Ok(record) => record.event,
            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
            Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
        };
        let mut after = live.clone();
        match event {
            Event::SlidesReplaced { .. } => {
                after.moment = Some(moment_of(&item.borrow()));
            }
            Event::LiveSlideChanged { text, .. } => {
                after.text = text.unwrap_or_default();
            }
            Event::BlankChanged { blank } => after.blank = blank.is_some(),
            _ => continue,
        }
        let before = std::mem::replace(&mut live, after);
        let Ok(settings) = core.ask(GetSettings {}).await else {
            return;
        };
        let todo = actions(&settings.obs, &before, &live);
        if todo.is_empty() {
            continue;
        }
        let Some(connection) = core.obs_connection().await else {
            continue;
        };
        for action in todo {
            let done = match &action {
                Action::Scene(scene) => obs.switch(&connection, scene).await,
                Action::Text(text) => match &settings.obs.text_source {
                    Some(source) => obs.set_text(&connection, source, text).await,
                    None => Ok(()),
                },
            };
            // `obs.state` reports the problem; one failure is enough.
            if done.is_err() {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_addresses() {
        assert_eq!(
            host_port("127.0.0.1:4455"),
            Some(("127.0.0.1".into(), 4455))
        );
        assert_eq!(
            host_port("ws://obs.local:4456/"),
            Some(("obs.local".into(), 4456))
        );
        assert_eq!(host_port("obs.local"), Some(("obs.local".into(), 4455)));
        assert_eq!(host_port("[::1]:4455"), Some(("::1".into(), 4455)));
        assert_eq!(host_port("obs:port"), None);
        assert_eq!(host_port(" "), None);
    }

    fn settings() -> ObsSettings {
        ObsSettings {
            address: Some("127.0.0.1:4455".into()),
            off: false,
            password_set: false,
            text_source: Some("Lyrics".into()),
            scenes: [
                (ObsMoment::Song, "Camera and words".to_owned()),
                (ObsMoment::Media, "Full screen".to_owned()),
                (ObsMoment::Blank, "Camera".to_owned()),
            ]
            .into_iter()
            .collect(),
        }
    }

    fn live(moment: Option<ObsMoment>, blank: bool, text: &str) -> Live {
        Live {
            moment,
            blank,
            text: text.into(),
        }
    }

    #[test]
    fn switches_scenes_by_what_is_live() {
        let s = settings();
        let song = live(Some(ObsMoment::Song), false, "Amazing grace");
        assert_eq!(
            actions(&s, &Live::default(), &song),
            [
                Action::Scene("Camera and words".into()),
                Action::Text("Amazing grace".into())
            ]
        );
        // The next slide only changes the words.
        let next = live(Some(ObsMoment::Song), false, "How sweet the sound");
        assert_eq!(
            actions(&s, &song, &next),
            [Action::Text("How sweet the sound".into())]
        );
        // Blanking shows its scene and empties the words; unblanking goes back.
        let blank = live(Some(ObsMoment::Song), true, "How sweet the sound");
        assert_eq!(
            actions(&s, &next, &blank),
            [Action::Scene("Camera".into()), Action::Text(String::new())]
        );
        assert_eq!(
            actions(&s, &blank, &next),
            [
                Action::Scene("Camera and words".into()),
                Action::Text("How sweet the sound".into())
            ]
        );
        // Slides have no scene chosen: the scene stays.
        let slides = live(Some(ObsMoment::Slides), false, "Welcome");
        assert_eq!(
            actions(&s, &next, &slides),
            [Action::Text("Welcome".into())]
        );
    }

    #[test]
    fn no_text_source_sends_no_words() {
        let mut s = settings();
        s.text_source = None;
        let song = live(Some(ObsMoment::Song), false, "Amazing grace");
        assert_eq!(
            actions(&s, &Live::default(), &song),
            [Action::Scene("Camera and words".into())]
        );
    }

    #[test]
    fn names_what_is_live() {
        assert_eq!(moment_of(&None), ObsMoment::Slides);
    }
}

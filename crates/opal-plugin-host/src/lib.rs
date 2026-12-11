//! Runs plugin code: each plugin's WebAssembly component
//! on its own thread, outside the core, within its permissions.
//!
//! [`PluginHost`] is the core's [`PluginCodePort`]. A plugin starts the
//! first time it is needed (a command, or an event it asked for), and
//! stops when it is turned off, removed or updated. Its code reaches Opal
//! only through the `opal:plugin/host` interface (`wit/opal-plugin.wit`):
//! commands and queries go through [`CoreHandle::call`] under the plugin's
//! scope, as MCP's do.

mod fetch;
mod runner;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use opal_api::{Event, ListPlugins, PluginInfo, Scope};
use opal_core::CoreHandle;
use opal_core::ports::{BoxFuture, PluginCodeError, PluginCodePort};
use tokio::sync::oneshot;

/// How often the time budget is checked.
const TICK: Duration = Duration::from_millis(100);

/// The most memory a plugin may use.
pub const MEMORY_LIMIT: usize = 64 * 1024 * 1024;
/// The most time one call into a plugin may take, not counting time spent
/// waiting on Opal or the network for it.
pub const TIME_LIMIT: Duration = Duration::from_secs(5);

/// Runs plugins' code. Clone it freely: clones share the plugins.
#[derive(Clone)]
pub struct PluginHost {
    inner: Arc<Inner>,
}

pub(crate) struct Inner {
    pub(crate) engine: wasmtime::Engine,
    /// Each plugin's data folder is `<data>/<id>/`.
    pub(crate) data: PathBuf,
    /// Opal's data folder, where plugins' logs are.
    pub(crate) data_dir: PathBuf,
    /// Where logs go.
    pub(crate) logs: PathBuf,
    pub(crate) core: OnceLock<CoreHandle>,
    pub(crate) runtime: tokio::runtime::Handle,
    /// The installed plugins, as `plugin.list` last said.
    pub(crate) plugins: Mutex<HashMap<String, PluginInfo>>,
    /// The plugins running now, by id.
    running: Mutex<HashMap<String, runner::Runner>>,
}

impl PluginHost {
    /// A host keeping plugins' data in `data_dir/plugin-data/` and their
    /// logs in `data_dir/plugin-logs/`. Call [`PluginHost::attach`] once
    /// the core is running.
    ///
    /// # Errors
    ///
    /// When wasmtime can't start on this computer.
    pub fn new(data_dir: &Path, runtime: tokio::runtime::Handle) -> Result<Self, String> {
        let mut config = wasmtime::Config::new();
        config.wasm_component_model(true);
        config.epoch_interruption(true);
        let engine = wasmtime::Engine::new(&config).map_err(|error| error.to_string())?;
        let ticking = engine.weak();
        std::thread::Builder::new()
            .name("opal-plugin-clock".into())
            .spawn(move || {
                while let Some(engine) = ticking.upgrade() {
                    engine.increment_epoch();
                    drop(engine);
                    std::thread::sleep(TICK);
                }
            })
            .map_err(|error| error.to_string())?;
        Ok(Self {
            inner: Arc::new(Inner {
                engine,
                data: data_dir.join("plugin-data"),
                logs: opal_plugins::log_file(data_dir, "x")
                    .parent()
                    .map_or_else(|| data_dir.join("plugin-logs"), Path::to_path_buf),
                data_dir: data_dir.to_path_buf(),
                core: OnceLock::new(),
                runtime,
                plugins: Mutex::new(HashMap::new()),
                running: Mutex::new(HashMap::new()),
            }),
        })
    }

    /// The port to give the core.
    #[must_use]
    pub fn port(&self) -> Arc<dyn PluginCodePort> {
        Arc::new(self.clone())
    }

    /// Connects the host to the running core: plugins' requests go to it,
    /// and the events they asked for come from it.
    pub fn attach(&self, core: CoreHandle) {
        if self.inner.core.set(core.clone()).is_err() {
            return;
        }
        let inner = Arc::clone(&self.inner);
        self.inner.runtime.spawn(async move {
            let mut events = core.subscribe();
            inner.refresh(&core).await;
            loop {
                match events.recv().await {
                    Ok(record) => {
                        if matches!(record.event, Event::PluginsChanged {}) {
                            inner.refresh(&core).await;
                        } else {
                            inner.send_event(&record.event);
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
        });
    }

    /// The plugin's log, as text: empty when it has written nothing.
    #[must_use]
    pub fn log(&self, plugin: &str) -> String {
        std::fs::read_to_string(self.inner.log_file(plugin)).unwrap_or_default()
    }
}

impl Inner {
    pub(crate) fn log_file(&self, plugin: &str) -> PathBuf {
        opal_plugins::log_file(&self.data_dir, plugin)
    }

    pub(crate) fn data_folder(&self, plugin: &str) -> PathBuf {
        self.data.join(plugin)
    }

    /// Reads the plugin list again, and stops plugins that are off, gone,
    /// or changed (updated, or with other permissions).
    async fn refresh(&self, core: &CoreHandle) {
        let Ok(list) = core.ask(ListPlugins {}).await else {
            return;
        };
        let now: HashMap<String, PluginInfo> = list
            .plugins
            .into_iter()
            .map(|plugin| (plugin.id.clone(), plugin))
            .collect();
        let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        running.retain(|id, runner| {
            now.get(id)
                .is_some_and(|plugin| plugin.enabled && plugin.has_code && runner.serves(plugin))
        });
        drop(running);
        // Data folders of removed plugins go with them.
        let before: Vec<String> = self
            .plugins
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .keys()
            .cloned()
            .collect();
        for id in before.iter().filter(|id| !now.contains_key(*id)) {
            let _ = std::fs::remove_dir_all(self.data_folder(id));
            let _ = std::fs::remove_file(self.log_file(id));
        }
        *self.plugins.lock().unwrap_or_else(PoisonError::into_inner) = now;
    }

    /// Sends `event` to every plugin that is on and asked for it, starting
    /// those not running yet.
    fn send_event(self: &Arc<Self>, event: &Event) {
        let Ok(value) = serde_json::to_value(event) else {
            return;
        };
        let Some(name) = value.get("type").and_then(serde_json::Value::as_str) else {
            return;
        };
        let wanted: Vec<PluginInfo> = self
            .plugins
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .filter(|plugin| {
                plugin.enabled && plugin.has_code && plugin.events.iter().any(|e| e == name)
            })
            .cloned()
            .collect();
        let text = value.to_string();
        for plugin in wanted {
            if let Some(runner) = self.runner(&plugin) {
                runner.send(runner::Job::Event {
                    name: name.to_owned(),
                    event: text.clone(),
                });
            }
        }
    }

    /// The plugin's runner, started if it isn't running.
    fn runner(self: &Arc<Self>, plugin: &PluginInfo) -> Option<runner::Runner> {
        let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(runner) = running.get(&plugin.id) {
            return Some(runner.clone());
        }
        let runner = runner::Runner::start(Arc::clone(self), plugin.clone())?;
        running.insert(plugin.id.clone(), runner.clone());
        Some(runner)
    }

    /// Stops `plugin` after its code broke: turns it off, and tells the
    /// person using Opal.
    pub(crate) fn stopped(&self, plugin: &str, problem: &str) {
        self.write_log(plugin, "error", &format!("stopped: {problem}"));
        self.running
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(plugin);
        let Some(core) = self.core.get().cloned() else {
            return;
        };
        let (id, problem) = (plugin.to_owned(), problem.to_owned());
        self.runtime.spawn(async move {
            let _ = core
                .call(
                    "plugin.set_enabled",
                    serde_json::json!({ "id": id, "enabled": false }),
                    Scope::Edit,
                )
                .await;
            let _ = core
                .call(
                    "plugin.notify",
                    serde_json::json!({ "id": id, "text": problem, "stopped": true }),
                    Scope::Control,
                )
                .await;
        });
    }

    /// Adds a line to the plugin's log.
    pub(crate) fn write_log(&self, plugin: &str, level: &str, text: &str) {
        use std::io::Write as _;
        let _ = std::fs::create_dir_all(&self.logs);
        let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.log_file(plugin))
        else {
            return;
        };
        let seconds = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |time| time.as_secs());
        let _ = writeln!(file, "{seconds} {level} {}", text.replace('\n', " "));
    }
}

impl PluginCodePort for PluginHost {
    fn run(
        &self,
        plugin: String,
        command: String,
        args: serde_json::Value,
    ) -> BoxFuture<'_, Result<(), PluginCodeError>> {
        Box::pin(async move {
            let info = self
                .inner
                .plugins
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(&plugin)
                .cloned();
            let info = if let Some(info) = info {
                info
            } else {
                // Added since the last refresh.
                if let Some(core) = self.inner.core.get() {
                    self.inner.refresh(core).await;
                }
                self.inner
                    .plugins
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .get(&plugin)
                    .cloned()
                    .ok_or_else(|| {
                        PluginCodeError::Unavailable("the plugin isn't installed".into())
                    })?
            };
            if !info.has_code {
                return Err(PluginCodeError::Unavailable(
                    "the plugin has no code".into(),
                ));
            }
            let runner = self.inner.runner(&info).ok_or_else(|| {
                PluginCodeError::Unavailable("the plugin's code couldn't be started".into())
            })?;
            let (reply, answer) = oneshot::channel();
            runner.send(runner::Job::Command {
                command,
                args: args.to_string(),
                reply,
            });
            answer.await.unwrap_or_else(|_| {
                Err(PluginCodeError::Stopped(
                    "the plugin stopped before it answered".into(),
                ))
            })
        })
    }
}

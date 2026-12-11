//! One plugin's thread: its component, its store, and the jobs sent to it.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Instant;

use opal_api::{PluginInfo, Scope};
use opal_core::ports::PluginCodeError;
use tokio::sync::oneshot;
use wasmtime::component::{Component, HasSelf, Linker, ResourceTable};
use wasmtime::{ResourceLimiter, Store, StoreLimits, StoreLimitsBuilder, UpdateDeadline};
use wasmtime_wasi::{FsPerms, WasiCtx, WasiCtxView, WasiView};

use crate::{Inner, MEMORY_LIMIT, TIME_LIMIT};

wasmtime::component::bindgen!({
    path: "../opal-plugin/wit",
    world: "plugin",
});

use opal::plugin::host::{Level, Request, Response};

/// Something for a plugin to do.
pub(crate) enum Job {
    /// Run one of its commands, and say how it went.
    Command {
        command: String,
        args: String,
        reply: oneshot::Sender<Result<(), PluginCodeError>>,
    },
    /// An event it asked for.
    Event { name: String, event: String },
}

/// A running plugin. Dropping every clone stops it.
#[derive(Clone)]
pub(crate) struct Runner {
    jobs: mpsc::Sender<Job>,
    /// What it was started as: a change means it must start again.
    started_as: Arc<PluginInfo>,
    /// When its code file was last changed, as it started.
    code_changed: Option<std::time::SystemTime>,
}

/// When `plugin`'s code file was last changed.
fn code_changed(plugin: &PluginInfo) -> Option<std::time::SystemTime> {
    std::fs::metadata(PathBuf::from(&plugin.folder).join("plugin.wasm"))
        .and_then(|metadata| metadata.modified())
        .ok()
}

impl Runner {
    /// Starts `plugin`'s thread.
    pub(crate) fn start(inner: Arc<Inner>, plugin: PluginInfo) -> Option<Self> {
        let (jobs, inbox) = mpsc::channel();
        let started_as = Arc::new(plugin.clone());
        let code_changed = code_changed(&plugin);
        std::thread::Builder::new()
            .name(format!("opal-plugin-{}", plugin.id))
            .spawn(move || run(&inner, &plugin, &inbox))
            .ok()?;
        Some(Self {
            jobs,
            started_as,
            code_changed,
        })
    }

    pub(crate) fn send(&self, job: Job) {
        let _ = self.jobs.send(job);
    }

    /// Whether this runner still serves `plugin` as it is now: the same
    /// version, code, folder and permissions. Settings may change while it
    /// runs.
    pub(crate) fn serves(&self, plugin: &PluginInfo) -> bool {
        let was = &self.started_as;
        was.version == plugin.version
            && self.code_changed == code_changed(plugin)
            && was.folder == plugin.folder
            && was.scope == plugin.scope
            && was.network == plugin.network
            && was.events == plugin.events
    }
}

/// The plugin's thread: starts its code, then does its jobs until every
/// runner is dropped or its code breaks.
fn run(inner: &Arc<Inner>, plugin: &PluginInfo, inbox: &mpsc::Receiver<Job>) {
    let mut instance = match Instance::start(inner, plugin) {
        Ok(instance) => instance,
        Err(Failure::Said(message)) => {
            inner.write_log(&plugin.id, "error", &format!("init: {message}"));
            fail_all(inbox, &PluginCodeError::Failed(message));
            return;
        }
        Err(Failure::Broke(problem)) => {
            inner.stopped(&plugin.id, &problem);
            fail_all(inbox, &PluginCodeError::Stopped(problem));
            return;
        }
    };
    while let Ok(job) = inbox.recv() {
        let result = match job {
            Job::Command {
                command,
                args,
                reply,
            } => {
                let result = instance.run_command(&command, &args);
                let answer = match &result {
                    Ok(()) => Ok(()),
                    Err(Failure::Said(message)) => Err(PluginCodeError::Failed(message.clone())),
                    Err(Failure::Broke(problem)) => Err(PluginCodeError::Stopped(problem.clone())),
                };
                let _ = reply.send(answer);
                result
            }
            Job::Event { name, event } => instance.on_event(&name, &event),
        };
        if let Err(Failure::Broke(problem)) = result {
            inner.stopped(&plugin.id, &problem);
            fail_all(inbox, &PluginCodeError::Stopped(problem));
            return;
        }
    }
}

/// Answers every waiting command with `error`.
fn fail_all(inbox: &mpsc::Receiver<Job>, error: &PluginCodeError) {
    while let Ok(job) = inbox.try_recv() {
        if let Job::Command { reply, .. } = job {
            let _ = reply.send(Err(error.clone()));
        }
    }
}

/// How a call into a plugin went wrong.
enum Failure {
    /// The plugin said so: it keeps running.
    Said(String),
    /// Its code broke: it stops.
    Broke(String),
}

/// A plugin's component, started.
struct Instance {
    store: Store<State>,
    plugin: Plugin,
}

impl Instance {
    fn start(inner: &Arc<Inner>, info: &PluginInfo) -> Result<Self, Failure> {
        let broke =
            |what: &str, error: wasmtime::Error| Failure::Broke(format!("{what}: {error:#}"));
        let folder = PathBuf::from(&info.folder);
        let component = Component::from_file(&inner.engine, folder.join("plugin.wasm"))
            .map_err(|error| broke("its code can't be read", error))?;
        let mut linker = Linker::<State>::new(&inner.engine);
        wasmtime_wasi::p2::add_to_linker_sync(&mut linker)
            .map_err(|error| broke("WASI can't be linked", error))?;
        Plugin::add_to_linker::<State, HasSelf<State>>(&mut linker, |state| state)
            .map_err(|error| broke("Opal's interface can't be linked", error))?;

        let data = inner.data_folder(&info.id);
        std::fs::create_dir_all(&data)
            .map_err(|error| Failure::Broke(format!("its data folder can't be made: {error}")))?;
        let mut wasi = WasiCtx::builder();
        wasi.preopened_dir(&folder, "/plugin", FsPerms::ReadOnly)
            .and_then(|wasi| wasi.preopened_dir(&data, "/data", FsPerms::ReadWrite))
            .map_err(|error| broke("its folders can't be opened", error))?;
        let state = State {
            wasi: wasi.build(),
            table: ResourceTable::new(),
            limits: Limits {
                limits: StoreLimitsBuilder::new().memory_size(MEMORY_LIMIT).build(),
                refused: false,
            },
            budget_ends: Instant::now() + TIME_LIMIT,
            inner: Arc::clone(inner),
            plugin: info.id.clone(),
            scope: info.scope,
            network: info.network.clone(),
            saved_file: data.join(".opal-state.json"),
        };
        let mut store = Store::new(&inner.engine, state);
        store.limiter(|state| &mut state.limits);
        store.set_epoch_deadline(1);
        store.epoch_deadline_callback(|context| {
            if Instant::now() < context.data().budget_ends {
                Ok(UpdateDeadline::Continue(1))
            } else {
                Err(wasmtime::Error::msg(format!(
                    "it ran for more than {} seconds",
                    TIME_LIMIT.as_secs()
                )))
            }
        });
        let plugin = Plugin::instantiate(&mut store, &component, &linker)
            .map_err(|error| broke("its code can't start", error))?;
        let mut instance = Self { store, plugin };
        instance.begin();
        let init = instance
            .plugin
            .opal_plugin_guest()
            .call_init(&mut instance.store);
        instance.settle(init)?;
        Ok(instance)
    }

    /// Starts a call's time budget.
    fn begin(&mut self) {
        let state = self.store.data_mut();
        state.budget_ends = Instant::now() + TIME_LIMIT;
        state.limits.refused = false;
    }

    fn run_command(&mut self, command: &str, args: &str) -> Result<(), Failure> {
        self.begin();
        let result =
            self.plugin
                .opal_plugin_guest()
                .call_run_command(&mut self.store, command, args);
        self.settle(result)
    }

    fn on_event(&mut self, name: &str, event: &str) -> Result<(), Failure> {
        self.begin();
        let result = self
            .plugin
            .opal_plugin_guest()
            .call_on_event(&mut self.store, name, event);
        self.settle(result.map(Ok))
    }

    /// Turns a call's result into how it went.
    fn settle(&self, result: wasmtime::Result<Result<(), String>>) -> Result<(), Failure> {
        match result {
            Ok(Ok(())) => Ok(()),
            Ok(Err(message)) => Err(Failure::Said(message)),
            // Code that can't have more memory usually gives up with a
            // trap of its own, so say why.
            Err(_) if self.store.data().limits.refused => Err(Failure::Broke(format!(
                "it used more than {} MiB of memory",
                MEMORY_LIMIT / (1024 * 1024)
            ))),
            Err(error) => Err(Failure::Broke(describe(&error))),
        }
    }
}

/// What broke, in English, for the log and the message.
fn describe(error: &wasmtime::Error) -> String {
    if let Some(trap) = error.downcast_ref::<wasmtime::Trap>() {
        return match trap {
            wasmtime::Trap::Interrupt => {
                format!("it ran for more than {} seconds", TIME_LIMIT.as_secs())
            }
            wasmtime::Trap::OutOfFuel => "it ran out of time".into(),
            other => format!("its code failed ({other})"),
        };
    }
    format!("{error:#}")
}

/// The store's limits, noting when memory was refused.
struct Limits {
    limits: StoreLimits,
    /// Whether the current call asked for more memory than it may have.
    refused: bool,
}

impl ResourceLimiter for Limits {
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        let allowed = self.limits.memory_growing(current, desired, maximum)?;
        self.refused |= !allowed;
        Ok(allowed)
    }

    fn table_growing(
        &mut self,
        current: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        self.limits.table_growing(current, desired, maximum)
    }
}

/// A plugin's store: WASI, its limits, and what the host functions need.
struct State {
    wasi: WasiCtx,
    table: ResourceTable,
    limits: Limits,
    /// When the current call's time is up. Host functions move it on by
    /// the time they spend, so waiting on Opal or the network is free.
    budget_ends: Instant,
    inner: Arc<Inner>,
    plugin: String,
    scope: Scope,
    network: Vec<String>,
    saved_file: PathBuf,
}

impl WasiView for State {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

impl State {
    /// Runs `work` without counting its time against the plugin.
    fn off_the_clock<T>(&mut self, work: impl FnOnce(&Self) -> T) -> T {
        let started = Instant::now();
        let result = work(self);
        self.budget_ends += started.elapsed();
        result
    }

    fn read_state(&self) -> serde_json::Map<String, serde_json::Value> {
        std::fs::read_to_string(&self.saved_file)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }
}

impl opal::plugin::host::Host for State {
    fn run(&mut self, id: String, args: String) -> Result<String, String> {
        if id.starts_with("plugin.") {
            return Err(format!("plugins can't run `{id}`"));
        }
        let args: serde_json::Value = if args.trim().is_empty() {
            serde_json::Value::Object(serde_json::Map::new())
        } else {
            serde_json::from_str(&args)
                .map_err(|error| format!("the arguments aren't JSON: {error}"))?
        };
        let Some(core) = self.inner.core.get().cloned() else {
            return Err("Opal isn't ready".into());
        };
        let scope = self.scope;
        self.off_the_clock(|state| {
            state
                .inner
                .runtime
                .block_on(core.call(&id, args, scope))
                .map(|value| value.to_string())
                .map_err(|error| error.to_string())
        })
    }

    fn settings(&mut self) -> String {
        // Asked each time, so a change made just before a command counts.
        let Some(core) = self.inner.core.get().cloned() else {
            return "{}".to_owned();
        };
        self.off_the_clock(|state| {
            state
                .inner
                .runtime
                .block_on(core.ask(opal_api::ListPlugins {}))
                .ok()
                .and_then(|list| {
                    list.plugins
                        .into_iter()
                        .find(|plugin| plugin.id == state.plugin)
                })
                .map_or_else(
                    || "{}".to_owned(),
                    |plugin| serde_json::Value::Object(plugin.settings).to_string(),
                )
        })
    }

    fn get_state(&mut self, key: String) -> Option<String> {
        self.read_state().get(&key).map(ToString::to_string)
    }

    fn set_state(&mut self, key: String, value: Option<String>) {
        let mut state = self.read_state();
        match value.and_then(|text| serde_json::from_str(&text).ok()) {
            Some(value) => {
                state.insert(key, value);
            }
            None => {
                state.remove(&key);
            }
        }
        let text = serde_json::Value::Object(state).to_string();
        let _ = std::fs::write(&self.saved_file, text);
    }

    fn fetch(&mut self, request: Request) -> Result<Response, String> {
        self.off_the_clock(|state| crate::fetch::fetch(&state.network, request))
    }

    fn log(&mut self, level: Level, text: String) {
        let level = match level {
            Level::Debug => "debug",
            Level::Info => "info",
            Level::Warning => "warning",
            Level::Error => "error",
        };
        self.inner.write_log(&self.plugin, level, &text);
    }

    fn notify(&mut self, text: String, problem: bool) {
        let Some(core) = self.inner.core.get().cloned() else {
            return;
        };
        let id = self.plugin.clone();
        self.inner.runtime.spawn(async move {
            let _ = core
                .call(
                    "plugin.notify",
                    serde_json::json!({ "id": id, "text": text, "problem": problem }),
                    Scope::Control,
                )
                .await;
        });
    }
}

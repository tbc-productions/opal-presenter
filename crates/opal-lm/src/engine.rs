//! Running a model: llama.cpp's server, started when it is first needed,
//! listening only on this computer with a key of its own, at low priority,
//! and stopped once it has been idle for a few minutes.

use std::io::Read;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::Error;

/// How long the server is kept after it was last used.
pub const IDLE: Duration = Duration::from_secs(300);
/// How long a model may take to load.
const LOADING: Duration = Duration::from_secs(180);
/// How long one answer may take.
const ANSWER: Duration = Duration::from_secs(600);
/// The context the model is given, in tokens.
const CONTEXT: u32 = 8192;

/// A running server.
pub struct Server {
    child: Arc<Mutex<Child>>,
    port: u16,
    key: String,
    model: PathBuf,
    gpu: bool,
    /// When it last answered.
    pub last_used: Instant,
}

impl Server {
    /// Starts `server` with `model`; on the GPU when `gpu`. Waits until the
    /// model is loaded, or `cancelled` says to stop.
    ///
    /// # Errors
    ///
    /// When the server can't start or the model can't be loaded.
    pub fn start(
        server: &Path,
        model: &Path,
        gpu: bool,
        cancelled: &dyn Fn() -> bool,
    ) -> Result<Self, Error> {
        let port = TcpListener::bind(("127.0.0.1", 0))
            .and_then(|listener| listener.local_addr())
            .map_err(Error::file)?
            .port();
        let mut bytes = [0_u8; 24];
        getrandom::fill(&mut bytes).map_err(|error| Error::Engine(error.to_string()))?;
        let key = bytes.iter().fold(String::new(), |mut key, b| {
            let _ = std::fmt::Write::write_fmt(&mut key, format_args!("{b:02x}"));
            key
        });
        let threads = std::thread::available_parallelism()
            .map_or(2, |n| (n.get() / 2).max(2))
            .to_string();
        let mut command = low_priority(server);
        command
            .arg("--model")
            .arg(model)
            .args(["--host", "127.0.0.1", "--port", &port.to_string()])
            .args(["--api-key", &key])
            .args(["--ctx-size", &CONTEXT.to_string()])
            .args(["--threads", &threads])
            .args(["--n-gpu-layers", if gpu { "999" } else { "0" }])
            .args(["--parallel", "1", "--no-webui"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if let Some(folder) = server.parent() {
            command.current_dir(folder);
        }
        let child = command
            .spawn()
            .map_err(|error| Error::Engine(error.to_string()))?;
        let running = Self {
            child: Arc::new(Mutex::new(child)),
            port,
            key,
            model: model.to_path_buf(),
            gpu,
            last_used: Instant::now(),
        };
        let started = Instant::now();
        loop {
            if cancelled() {
                return Err(Error::Cancelled);
            }
            let stopped = running
                .child
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .try_wait();
            if let Ok(Some(status)) = stopped {
                return Err(Error::Engine(format!("the engine stopped ({status})")));
            }
            if running.healthy() {
                return Ok(running);
            }
            if started.elapsed() > LOADING {
                return Err(Error::Engine("the model took too long to load".into()));
            }
            std::thread::sleep(Duration::from_millis(250));
        }
    }

    /// What stops the server from another thread, even while it answers.
    #[must_use]
    pub fn killer(&self) -> Arc<Mutex<Child>> {
        Arc::clone(&self.child)
    }

    /// Whether this server runs `model` the way asked.
    #[must_use]
    pub fn runs(&self, model: &Path, gpu: bool) -> bool {
        self.model == model && self.gpu == gpu
    }

    fn agent(timeout: Duration) -> ureq::Agent {
        ureq::Agent::config_builder()
            .timeout_global(Some(timeout))
            .http_status_as_error(false)
            .build()
            .into()
    }

    fn healthy(&self) -> bool {
        Self::agent(Duration::from_secs(2))
            .get(format!("http://127.0.0.1:{}/health", self.port))
            .header("Authorization", format!("Bearer {}", self.key))
            .call()
            .is_ok_and(|response| response.status() == 200)
    }

    /// Asks the model: `system` instructions, the `user` message, and an
    /// answer held to the JSON Schema `schema`. Returns the answer's text.
    ///
    /// # Errors
    ///
    /// When the server can't be reached or doesn't answer.
    pub fn chat(&mut self, system: &str, user: &str, schema: &str) -> Result<String, Error> {
        // Written out, so the schema's properties keep their order.
        let quoted = |text: &str| serde_json::Value::from(text).to_string();
        let body = format!(
            r#"{{"messages":[{{"role":"system","content":{}}},{{"role":"user","content":{}}}],"temperature":0,"max_tokens":4000,"response_format":{{"type":"json_schema","json_schema":{{"name":"song","schema":{schema}}}}}}}"#,
            quoted(system),
            quoted(user),
        );
        let mut response = Self::agent(ANSWER)
            .post(format!(
                "http://127.0.0.1:{}/v1/chat/completions",
                self.port
            ))
            .header("Authorization", format!("Bearer {}", self.key))
            .header("Content-Type", "application/json")
            .send(body)
            .map_err(|error| Error::Engine(error.to_string()))?;
        let mut text = String::new();
        response
            .body_mut()
            .as_reader()
            .read_to_string(&mut text)
            .map_err(|error| Error::Engine(error.to_string()))?;
        self.last_used = Instant::now();
        if response.status() != 200 {
            return Err(Error::Engine(format!(
                "the engine answered {}",
                response.status()
            )));
        }
        let answer: serde_json::Value =
            serde_json::from_str(&text).map_err(|error| Error::Engine(error.to_string()))?;
        answer["choices"][0]["message"]["content"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| Error::Engine("the engine's answer was empty".into()))
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let mut child = self
            .child
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// A command that runs `program` below normal priority, so slides and
/// video keep the computer first.
fn low_priority(program: &Path) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // BELOW_NORMAL_PRIORITY_CLASS, and no console window.
        const FLAGS: u32 = 0x0000_4000 | 0x0800_0000;
        let mut command = Command::new(program);
        command.creation_flags(FLAGS);
        command
    }
    #[cfg(not(windows))]
    {
        if Path::new("/usr/bin/nice").exists() {
            let mut command = Command::new("/usr/bin/nice");
            command.args(["-n", "10"]).arg(program);
            command
        } else {
            Command::new(program)
        }
    }
}

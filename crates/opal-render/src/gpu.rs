//! The one wgpu device that the interface, the renderer and every output
//! share, and the submission gate that keeps them from tripping over each
//! other.

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

/// Why a GPU could not be set up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GpuError {
    /// No usable adapter was found, for example on a CI runner without a GPU.
    NoAdapter(String),
    /// An adapter was found but a device could not be created on it.
    Device(String),
}

impl fmt::Display for GpuError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoAdapter(why) => write!(f, "no GPU adapter found: {why}"),
            Self::Device(why) => write!(f, "could not create a GPU device: {why}"),
        }
    }
}

impl std::error::Error for GpuError {}

/// The shared GPU context.
///
/// Created once per process. Cloning it is cheap: every field is a handle.
#[derive(Clone, Debug)]
pub struct Gpu {
    /// The wgpu instance, needed to create surfaces for windows.
    pub instance: wgpu::Instance,
    /// The adapter the device was created from.
    pub adapter: wgpu::Adapter,
    /// The shared device.
    pub device: wgpu::Device,
    /// The shared queue.
    pub queue: wgpu::Queue,
    /// Every queue submission and surface reconfiguration goes through this.
    pub gate: Arc<SubmitGate>,
}

impl Gpu {
    /// Picks the high-performance adapter and creates the shared device with
    /// the adapter's own limits.
    ///
    /// The limits matter: Slint's automatic set-up would ask for WebGL 2
    /// limits, which are too small for vello's compute shaders (output rule 5
    /// in `docs/architecture.md`).
    pub fn new() -> Result<Self, GpuError> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            ..Default::default()
        }))
        .map_err(|error| GpuError::NoAdapter(error.to_string()))?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("Opal shared device"),
            required_features: wgpu::Features::empty(),
            required_limits: adapter.limits(),
            ..Default::default()
        }))
        .map_err(|error| GpuError::Device(error.to_string()))?;
        device.on_uncaptured_error(Arc::new(uncaptured_error));
        Ok(Self {
            instance,
            adapter,
            device,
            queue,
            gate: Arc::new(SubmitGate::default()),
        })
    }

    /// A one-line description of the adapter, for logs and test output.
    #[must_use]
    pub fn describe(&self) -> String {
        let info = self.adapter.get_info();
        format!("{} ({:?})", info.name, info.backend)
    }

    /// Waits until the GPU has finished all submitted work.
    pub fn wait_idle(&self) {
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
    }
}

/// What happens to a wgpu error that nobody was waiting for: a surface
/// that couldn't be reconfigured is told once and survived (it keeps its
/// last configuration, and whoever reconfigures it tries again on its next
/// frame); anything else stops Opal, as wgpu does by default.
#[allow(
    clippy::needless_pass_by_value,
    reason = "wgpu hands the handler the error"
)]
fn uncaptured_error(error: wgpu::Error) {
    let message = error.to_string();
    if is_configure_error(&message) {
        tell_once(&message);
        return;
    }
    panic!("wgpu error: {message}");
}

/// Whether a wgpu error is about reconfiguring a surface.
fn is_configure_error(message: &str) -> bool {
    message.contains("Surface::configure")
}

/// Whether a failed reconfiguration has been logged yet.
static TOLD: AtomicBool = AtomicBool::new(false);

/// Logs a failed reconfiguration the first time only, so a window that
/// keeps failing doesn't fill the log a frame at a time.
fn tell_once(message: &str) {
    if !TOLD.swap(true, Ordering::Relaxed) {
        eprintln!(
            "[opal-render] a window's drawing surface couldn't be reconfigured; \
             it keeps its last size and tries again (told once): {message}"
        );
    }
}

/// Serialises queue submissions against surface reconfiguration.
///
/// In wgpu 30, `Surface::configure` waits for the device to go idle and fails
/// if another thread submits during that wait (output rule 1). With one
/// device shared by Slint and several render threads, every submission and
/// present happens inside the gate, and every configure first closes it.
///
/// Any number of threads may be inside at once; closing waits for them to
/// leave and keeps new ones out until it is reopened.
#[derive(Default)]
pub struct SubmitGate {
    state: Mutex<GateState>,
    changed: Condvar,
}

impl fmt::Debug for SubmitGate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = self.lock();
        f.debug_struct("SubmitGate")
            .field("closers", &state.closers)
            .field("inside", &state.inside)
            .field("forced_open", &state.forced_open)
            .finish()
    }
}

#[derive(Default)]
struct GateState {
    closers: u32,
    inside: u32,
    forced_open: bool,
}

impl SubmitGate {
    fn lock(&self) -> MutexGuard<'_, GateState> {
        // The state is a pair of counters, valid even if a holder panicked.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs `f`, which submits or presents, while no reconfiguration is under
    /// way.
    pub fn submit<R>(&self, f: impl FnOnce() -> R) -> R {
        self.enter();
        let guard = LeaveOnDrop(self);
        let result = f();
        drop(guard);
        result
    }

    /// Runs `f`, which reconfigures or drops a surface, with every other
    /// submitter kept out.
    pub fn exclusive<R>(&self, f: impl FnOnce() -> R) -> R {
        self.close();
        let guard = OpenOnDrop(self);
        let result = f();
        drop(guard);
        result
    }

    /// Reconfigures `surface` with every other submitter kept out.
    ///
    /// # Errors
    ///
    /// When wgpu refuses: the surface keeps its last configuration, and the
    /// caller tries again on its next frame. Only the first failure is
    /// logged.
    pub fn configure(
        &self,
        surface: &wgpu::Surface<'_>,
        device: &wgpu::Device,
        config: &wgpu::SurfaceConfiguration,
    ) -> Result<(), String> {
        self.exclusive(|| {
            let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
            surface.configure(device, config);
            match pollster::block_on(scope.pop()) {
                None => Ok(()),
                Some(error) => {
                    let message = error.to_string();
                    tell_once(&message);
                    Err(message)
                }
            }
        })
    }

    /// Enters the gate, waiting while it is closed. Pair with [`Self::leave`].
    pub fn enter(&self) {
        let mut state = self.lock();
        while state.closers > 0 && !state.forced_open {
            state = self
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
        state.inside += 1;
    }

    /// Leaves the gate after [`Self::enter`].
    pub fn leave(&self) {
        let mut state = self.lock();
        state.inside = state.inside.saturating_sub(1);
        drop(state);
        self.changed.notify_all();
    }

    /// Closes the gate: new submitters wait, and this returns once those
    /// inside have left. Pair with [`Self::open`].
    ///
    /// The calling thread must not be inside the gate itself.
    pub fn close(&self) {
        let mut state = self.lock();
        state.closers += 1;
        while state.inside > 0 && !state.forced_open {
            state = self
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Reopens the gate after [`Self::close`].
    pub fn open(&self) {
        let mut state = self.lock();
        state.closers = state.closers.saturating_sub(1);
        drop(state);
        self.changed.notify_all();
    }

    /// Opens the gate for good, whoever holds it. Used at shutdown, when the
    /// event loop may have stopped between closing the gate and reopening it,
    /// so render threads can never be left waiting.
    pub fn force_open(&self) {
        self.lock().forced_open = true;
        self.changed.notify_all();
    }
}

struct LeaveOnDrop<'a>(&'a SubmitGate);

impl Drop for LeaveOnDrop<'_> {
    fn drop(&mut self) {
        self.0.leave();
    }
}

struct OpenOnDrop<'a>(&'a SubmitGate);

impl Drop for OpenOnDrop<'_> {
    fn drop(&mut self) {
        self.0.open();
    }
}

#[cfg(test)]
mod tests {
    use super::SubmitGate;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::time::Duration;

    #[test]
    fn closing_waits_for_submitters_and_keeps_new_ones_out() {
        let gate = Arc::new(SubmitGate::default());
        let inside = Arc::new(AtomicU32::new(0));
        let overlap = Arc::new(AtomicBool::new(false));
        let configuring = Arc::new(AtomicBool::new(false));
        let mut threads = Vec::new();
        for _ in 0..4 {
            let (gate, inside, overlap, configuring) = (
                gate.clone(),
                inside.clone(),
                overlap.clone(),
                configuring.clone(),
            );
            threads.push(std::thread::spawn(move || {
                for _ in 0..200 {
                    gate.submit(|| {
                        inside.fetch_add(1, Ordering::SeqCst);
                        if configuring.load(Ordering::SeqCst) {
                            overlap.store(true, Ordering::SeqCst);
                        }
                        std::thread::yield_now();
                        inside.fetch_sub(1, Ordering::SeqCst);
                    });
                }
            }));
        }
        for _ in 0..100 {
            gate.exclusive(|| {
                configuring.store(true, Ordering::SeqCst);
                assert_eq!(inside.load(Ordering::SeqCst), 0);
                std::thread::yield_now();
                configuring.store(false, Ordering::SeqCst);
            });
        }
        for thread in threads {
            thread.join().unwrap();
        }
        assert!(!overlap.load(Ordering::SeqCst));
    }

    #[test]
    fn force_open_releases_waiting_submitters() {
        let gate = Arc::new(SubmitGate::default());
        gate.close();
        let waiter = {
            let gate = gate.clone();
            std::thread::spawn(move || gate.submit(|| 7))
        };
        std::thread::sleep(Duration::from_millis(20));
        assert!(!waiter.is_finished());
        gate.force_open();
        assert_eq!(waiter.join().unwrap(), 7);
    }

    #[test]
    fn only_reconfiguring_errors_are_survived() {
        assert!(super::is_configure_error(
            "Validation Error\n\nCaused by:\n  In Surface::configure\n    Failed to wait for GPU to come idle before reconfiguring the Surface\n"
        ));
        assert!(!super::is_configure_error(
            "Validation Error\n\nCaused by:\n  In Queue::submit\n"
        ));
        // Anything else still stops, as wgpu's own handler does.
        let stopped = std::panic::catch_unwind(|| {
            super::uncaptured_error(wgpu::Error::Internal {
                source: "boom".into(),
                description: "In Queue::submit".into(),
            });
        });
        assert!(stopped.is_err());
    }

    #[test]
    fn a_panicking_submitter_still_leaves() {
        let gate = Arc::new(SubmitGate::default());
        let g = gate.clone();
        let _ = std::thread::spawn(move || g.submit(|| panic!("boom"))).join();
        // Would hang if the panic had left the gate occupied.
        gate.exclusive(|| ());
    }
}

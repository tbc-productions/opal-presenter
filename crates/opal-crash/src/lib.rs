//! Reports of bugs that stopped something in Opal.
//!
//! A bug in Rust shows itself as a panic. [`install`] sets a panic hook
//! that writes what happened (the problem, where in the code, the stack and
//! the version) to a report file in the reports folder, as plain text that
//! can be attached to a bug report.
//!
//! Where a panic is caught and Opal keeps running ([`guard`], or the core's
//! own command lanes through [`handled`]), its report is moved to the
//! `seen` folder inside the reports folder, as it has been dealt with then.
//! A report left in the reports folder itself is one nobody has seen: Opal
//! stopped before it could say anything, and the next start shows it
//! ([`unread`]) until it is dismissed ([`dismiss`]).

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fmt::Write as _;
use std::panic::{AssertUnwindSafe, PanicHookInfo};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::{Mutex, OnceLock};
use std::task::{Context, Poll};

/// The folder inside the reports folder that reports go to once seen.
const SEEN: &str = "seen";

/// How many reports are kept, seen or not; older ones are removed.
const KEEP: usize = 20;

/// What a report says about one bug.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// The report's name, which is its file's name without `.txt`
    /// (`crash-20261205-101112`). Unique in the reports folder.
    pub id: String,
    /// When it happened, as an RFC 3339 time in UTC.
    pub when: String,
    /// What went wrong, as the code said it.
    pub problem: String,
    /// Where in the code (`file:line:column`), when known.
    pub place: Option<String>,
    /// The whole report, as written to its file.
    pub text: String,
    /// The report's file, when one was written.
    pub path: Option<PathBuf>,
}

/// The reports folder (none when reports aren't kept) and the version of
/// Opal running, set once by [`install`].
struct Setup {
    dir: Option<PathBuf>,
    version: String,
}

static SETUP: OnceLock<Setup> = OnceLock::new();

/// Reports already written in this run, by place and problem, so a bug that
/// happens again and again (in something run every frame, say) is written
/// once.
static WRITTEN: Mutex<Option<HashMap<String, Report>>> = Mutex::new(None);

/// Whoever [`on_caught`] asked to be told.
type Told = Rc<dyn Fn(Report)>;

thread_local! {
    /// The report of the panic this thread is unwinding from, for whoever
    /// catches it.
    static PENDING: RefCell<Option<Report>> = const { RefCell::new(None) };
    /// Told about each panic [`guard`] catches on this thread.
    static ON_CAUGHT: RefCell<Option<Told>> = RefCell::new(None);
    /// Set while the hook runs, so a panic inside it isn't reported again.
    static IN_HOOK: Cell<bool> = const { Cell::new(false) };
}

/// Sets the panic hook. Reports go to `dir`; with `None` (a trial run that
/// keeps nothing), they are only printed and passed to whoever catches the
/// panic. `version` goes in each report. Panics are still printed as
/// before. Only the first call counts.
pub fn install(dir: Option<PathBuf>, version: &str) {
    if SETUP
        .set(Setup {
            dir,
            version: version.to_owned(),
        })
        .is_err()
    {
        return;
    }
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        before(info);
        if IN_HOOK.with(|flag| flag.replace(true)) {
            return;
        }
        // Writing the report must never take the app down itself.
        if let Ok(report) = std::panic::catch_unwind(AssertUnwindSafe(|| record(info))) {
            PENDING.with(|pending| *pending.borrow_mut() = Some(report));
        }
        IN_HOOK.with(|flag| flag.set(false));
    }));
}

/// Runs `f`, and if it panics, keeps going: the panic's report is marked as
/// seen, whoever asked with [`on_caught`] is told, and the default value is
/// returned in place of `f`'s.
///
/// For everything the windowing system calls into (clicks, keys, timers):
/// a panic can't unwind out of those, and the app would stop.
pub fn guard<R: Default>(f: impl FnOnce() -> R) -> R {
    match std::panic::catch_unwind(AssertUnwindSafe(f)) {
        Ok(value) => value,
        Err(payload) => {
            caught(payload.as_ref());
            R::default()
        }
    }
}

/// `future`, run as [`guard`] runs a function: if a step of it panics, it
/// stops there (as if it had finished), and the panic is dealt with as
/// [`guard`] deals with one. For tasks on the windowing system's event
/// loop.
pub fn guard_future<F: Future<Output = ()>>(future: F) -> Guarded<F> {
    Guarded {
        inner: Some(Box::pin(future)),
    }
}

/// A future run by [`guard_future`].
pub struct Guarded<F> {
    /// The future, until it finishes or panics.
    inner: Option<Pin<Box<F>>>,
}

impl<F: Future<Output = ()>> Future for Guarded<F> {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        let Some(inner) = self.inner.as_mut() else {
            return Poll::Ready(());
        };
        match std::panic::catch_unwind(AssertUnwindSafe(|| inner.as_mut().poll(cx))) {
            Ok(Poll::Pending) => Poll::Pending,
            Ok(Poll::Ready(())) => {
                self.inner = None;
                Poll::Ready(())
            }
            Err(payload) => {
                self.inner = None;
                caught(payload.as_ref());
                Poll::Ready(())
            }
        }
    }
}

/// Deals with a panic caught on this thread: its report is marked as seen
/// and whoever asked with [`on_caught`] is told.
fn caught(payload: &(dyn Any + Send)) {
    let report = handled().unwrap_or_else(|| unrecorded(payload));
    let told = ON_CAUGHT.with(|on| on.borrow().clone());
    if let Some(told) = told {
        let _ = std::panic::catch_unwind(AssertUnwindSafe(|| told(report)));
    }
}

/// Says that this thread caught the panic it was unwinding from: its
/// report is marked as seen and returned.
#[allow(
    clippy::must_use_candidate,
    reason = "a catcher that shows its own error only needs the report marked"
)]
pub fn handled() -> Option<Report> {
    let mut report = PENDING.with(|pending| pending.borrow_mut().take())?;
    if let Some(path) = &report.path
        && let Some(moved) = mark_seen(path)
    {
        report.path = Some(moved);
    }
    Some(report)
}

/// Asks to be told, on this thread, about each panic [`guard`] catches. A
/// later call replaces an earlier one.
pub fn on_caught(f: impl Fn(Report) + 'static) {
    ON_CAUGHT.with(|on| *on.borrow_mut() = Some(Rc::new(f)));
}

/// The reports in `dir` nobody has seen, newest first.
#[must_use]
pub fn unread(dir: &Path) -> Vec<Report> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut reports: Vec<Report> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "txt"))
        .filter_map(|path| read(&path))
        .collect();
    reports.sort_by(|a, b| b.id.cmp(&a.id));
    reports
}

/// Marks the reports in `dir` named `ids` as seen. Names that aren't
/// unread reports there are passed over.
pub fn dismiss(dir: &Path, ids: &[String]) {
    for id in ids {
        if valid_id(id) {
            let _ = mark_seen(&dir.join(format!("{id}.txt")));
        }
    }
}

/// The file of the report named `id` in `dir`, seen or not.
#[must_use]
pub fn path_of(dir: &Path, id: &str) -> Option<PathBuf> {
    if !valid_id(id) {
        return None;
    }
    let name = format!("{id}.txt");
    [dir.join(&name), dir.join(SEEN).join(&name)]
        .into_iter()
        .find(|path| path.is_file())
}

/// A report's name is a file name and nothing else.
fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Writes the report of the panic `info` describes (once for each place
/// and problem in a run) and returns it.
fn record(info: &PanicHookInfo<'_>) -> Report {
    let problem = message(info.payload());
    let place = info
        .location()
        .map(|at| format!("{}:{}:{}", at.file(), at.line(), at.column()));
    let key = format!("{}\n{problem}", place.as_deref().unwrap_or_default());
    if let Some(earlier) = WRITTEN
        .lock()
        .ok()
        .and_then(|written| written.as_ref()?.get(&key).cloned())
    {
        return earlier;
    }
    let setup = SETUP.get();
    let now = jiff::Timestamp::now();
    let thread = std::thread::current();
    let mut report = Report {
        id: format!("crash-{}", now.strftime("%Y%m%d-%H%M%S")),
        when: now.to_string(),
        text: report_text(
            setup.map_or("", |s| s.version.as_str()),
            &now.to_string(),
            thread.name().unwrap_or("unnamed"),
            place.as_deref(),
            &problem,
            &std::backtrace::Backtrace::force_capture().to_string(),
        ),
        problem,
        place,
        path: None,
    };
    if let Some(dir) = setup.and_then(|s| s.dir.as_deref()) {
        report.path = write(dir, &mut report.id, &report.text);
    }
    if let Ok(mut written) = WRITTEN.lock() {
        written
            .get_or_insert_with(HashMap::new)
            .insert(key, report.clone());
    }
    report
}

/// A report's text. Its first lines are read back by [`read`].
fn report_text(
    version: &str,
    when: &str,
    thread: &str,
    place: Option<&str>,
    problem: &str,
    backtrace: &str,
) -> String {
    let mut text = String::new();
    let _ = writeln!(text, "Opal Presenter {version}");
    let _ = writeln!(text, "When: {when}");
    let _ = writeln!(
        text,
        "System: {} {}",
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    let _ = writeln!(text, "Thread: {thread}");
    if let Some(place) = place {
        let _ = writeln!(text, "Where: {place}");
    }
    let _ = writeln!(text, "Problem: {problem}");
    let _ = write!(text, "\nBacktrace:\n{backtrace}");
    text
}

/// Writes `text` to a new report file in `dir`, making `id` unique there,
/// and removes the oldest reports past [`KEEP`].
fn write(dir: &Path, id: &mut String, text: &str) -> Option<PathBuf> {
    std::fs::create_dir_all(dir).ok()?;
    let base = id.clone();
    let mut n = 1;
    while path_of(dir, id).is_some() {
        n += 1;
        *id = format!("{base}-{n}");
    }
    let path = dir.join(format!("{id}.txt"));
    std::fs::write(&path, text).ok()?;
    prune(dir);
    Some(path)
}

/// Removes the oldest reports, seen or not, past [`KEEP`].
fn prune(dir: &Path) {
    let mut all: Vec<PathBuf> = [dir.to_path_buf(), dir.join(SEEN)]
        .iter()
        .filter_map(|folder| std::fs::read_dir(folder).ok())
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "txt"))
        .collect();
    if all.len() <= KEEP {
        return;
    }
    all.sort_by_key(|path| path.file_name().map(std::ffi::OsStr::to_owned));
    for path in &all[..all.len() - KEEP] {
        let _ = std::fs::remove_file(path);
    }
}

/// Moves the unread report at `path` to the seen folder beside it.
fn mark_seen(path: &Path) -> Option<PathBuf> {
    let dir = path.parent()?;
    if dir.file_name().is_some_and(|name| name == SEEN) || !path.is_file() {
        return None;
    }
    let seen = dir.join(SEEN);
    std::fs::create_dir_all(&seen).ok()?;
    let moved = seen.join(path.file_name()?);
    std::fs::rename(path, &moved).ok()?;
    Some(moved)
}

/// Reads the report at `path` back.
fn read(path: &Path) -> Option<Report> {
    let text = std::fs::read_to_string(path).ok()?;
    let id = path.file_stem()?.to_str()?.to_owned();
    let head = text.split("\nBacktrace:").next().unwrap_or_default();
    let line = |label: &str| {
        head.lines()
            .find_map(|line| line.strip_prefix(label))
            .map(str::to_owned)
    };
    // The problem can run over several lines: it is the rest of the head.
    let problem = head
        .find("\nProblem: ")
        .map_or_default(|at| head[at + "\nProblem: ".len()..].trim_end().to_owned());
    Some(Report {
        when: line("When: ").unwrap_or_default(),
        place: line("Where: "),
        problem,
        id,
        path: Some(path.to_path_buf()),
        text,
    })
}

/// A report for a panic the hook didn't see (it wasn't installed, or the
/// hook itself failed).
fn unrecorded(payload: &(dyn Any + Send)) -> Report {
    let problem = message(payload);
    Report {
        id: String::new(),
        when: jiff::Timestamp::now().to_string(),
        text: problem.clone(),
        problem,
        place: None,
        path: None,
    }
}

/// What a panic said.
fn message(payload: &(dyn Any + Send)) -> String {
    payload
        .downcast_ref::<&str>()
        .map(|text| (*text).to_owned())
        .or_else(|| payload.downcast_ref::<String>().cloned())
        .unwrap_or_else(|| "an unknown problem".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("opal-crash-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_written_report_reads_back() {
        let dir = folder("read");
        let text = report_text(
            "1.2.3",
            "2026-12-05T10:11:12Z",
            "main",
            Some("src/sheet.rs:205:19"),
            "start byte index 41 is not a char boundary\nsecond line",
            "0: somewhere\n",
        );
        let mut id = "crash-20261205-101112".to_owned();
        let path = write(&dir, &mut id, &text).unwrap();
        let reports = unread(&dir);
        assert_eq!(reports.len(), 1);
        let report = &reports[0];
        assert_eq!(report.id, "crash-20261205-101112");
        assert_eq!(report.when, "2026-12-05T10:11:12Z");
        assert_eq!(report.place.as_deref(), Some("src/sheet.rs:205:19"));
        assert_eq!(
            report.problem,
            "start byte index 41 is not a char boundary\nsecond line"
        );
        assert_eq!(report.path.as_deref(), Some(path.as_path()));
        assert!(report.text.contains("0: somewhere"));

        // A second report in the same second gets a name of its own.
        let mut again = "crash-20261205-101112".to_owned();
        write(&dir, &mut again, &text).unwrap();
        assert_eq!(again, "crash-20261205-101112-2");
        assert_eq!(unread(&dir)[0].id, again, "newest first");

        dismiss(&dir, &[id.clone(), "../nope".to_owned()]);
        assert_eq!(unread(&dir).len(), 1);
        assert!(path_of(&dir, &id).unwrap().starts_with(dir.join(SEEN)));
        assert_eq!(path_of(&dir, "../nope"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_the_newest_reports_are_kept() {
        let dir = folder("prune");
        for n in 0..KEEP + 3 {
            let mut id = format!("crash-{n:04}");
            write(&dir, &mut id, "Problem: x\n").unwrap();
        }
        let left = unread(&dir);
        assert_eq!(left.len(), KEEP);
        assert_eq!(left.last().unwrap().id, "crash-0003");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn guard_keeps_going_and_tells() {
        let told: Rc<RefCell<Vec<Report>>> = Rc::default();
        let into = told.clone();
        on_caught(move |report| into.borrow_mut().push(report));
        let value: u32 = guard(|| panic!("boom"));
        assert_eq!(value, 0);
        assert_eq!(guard(|| 7), 7);
        let told = told.borrow();
        assert_eq!(told.len(), 1);
        assert_eq!(told[0].problem, "boom");
    }

    #[test]
    fn a_guarded_future_stops_where_it_panics() {
        let told: Rc<RefCell<Vec<Report>>> = Rc::default();
        let into = told.clone();
        on_caught(move |report| into.borrow_mut().push(report));
        let mut future = guard_future(async { panic!("later") });
        let waker = std::task::Waker::noop();
        let mut cx = Context::from_waker(waker);
        assert_eq!(Pin::new(&mut future).poll(&mut cx), Poll::Ready(()));
        assert_eq!(Pin::new(&mut future).poll(&mut cx), Poll::Ready(()));
        assert_eq!(told.borrow().len(), 1);
        assert_eq!(told.borrow()[0].problem, "later");
    }
}

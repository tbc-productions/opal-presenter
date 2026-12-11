//! Crash reports through the core: listing those nobody has seen
//! (`app.crash_reports`), showing one in its folder
//! (`app.show_crash_report`) and dismissing them
//! (`app.dismiss_crash_reports`).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use opal_api::{ApiError, DismissCrashReports, ListCrashReports, QueryResponse, ShowCrashReport};
use opal_core::CoreBuilder;

/// A files port that remembers what it was asked to show.
#[derive(Default)]
struct Shown(Mutex<Vec<PathBuf>>);

impl opal_core::ports::FilesPort for Shown {
    fn reveal(&self, path: &Path) -> Result<(), String> {
        self.0.lock().unwrap().push(path.to_path_buf());
        Ok(())
    }
}

const REPORT: &str = "Opal Presenter 0.1.0
When: 2026-12-05T10:11:12Z
System: macos aarch64
Thread: main
Where: crates/opal-ui/src/editing/sheet.rs:205:19
Problem: start byte index 41 is not a char boundary

Backtrace:
   0: somewhere
";

async fn unread(core: &opal_core::CoreHandle) -> Vec<opal_api::CrashReport> {
    match core.query(ListCrashReports {}).await.unwrap() {
        QueryResponse::ListCrashReports(list) => list.reports,
        other => panic!("not a list of crash reports: {other:?}"),
    }
}

#[tokio::test]
async fn reports_are_listed_shown_and_dismissed() {
    let dir = std::env::temp_dir().join(format!("opal-core-crash-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("crash-20261205-101112.txt"), REPORT).unwrap();
    let shown = Arc::new(Shown::default());
    let core = CoreBuilder::new()
        .crash_dir(&dir)
        .files_port(shown.clone())
        .spawn();

    let reports = unread(&core).await;
    assert_eq!(reports.len(), 1);
    let report = &reports[0];
    assert_eq!(report.id, "crash-20261205-101112");
    assert_eq!(report.problem, "start byte index 41 is not a char boundary");
    assert_eq!(
        report.place.as_deref(),
        Some("crates/opal-ui/src/editing/sheet.rs:205:19")
    );
    assert_eq!(report.details, REPORT);

    core.dispatch(ShowCrashReport {
        id: report.id.clone(),
    })
    .await
    .unwrap();
    assert_eq!(
        *shown.0.lock().unwrap(),
        vec![dir.join("crash-20261205-101112.txt")]
    );

    core.dispatch(DismissCrashReports {}).await.unwrap();
    assert_eq!(unread(&core).await, Vec::new());
    // Still there to show after it has been seen.
    core.dispatch(ShowCrashReport {
        id: report.id.clone(),
    })
    .await
    .unwrap();

    let error = core
        .dispatch(ShowCrashReport {
            id: "../settings".into(),
        })
        .await
        .unwrap_err();
    assert!(matches!(error, ApiError::FileError { .. }), "{error:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn without_a_folder_there_are_none() {
    let core = CoreBuilder::new().spawn();
    assert_eq!(unread(&core).await, Vec::new());
}

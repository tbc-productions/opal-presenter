//! The computer's own spell checker, where there is one: a plainly
//! misspelt word is caught and a plain word is not. Skipped on computers
//! without a checker or without an English dictionary, and on a Mac
//! outside a login session (a CI machine started as a system service),
//! where the system's spelling service can't be reached.

use std::sync::mpsc;
use std::time::Duration;

use opal_spell::{Checker, Piece};

#[test]
fn the_system_checker_catches_a_plain_misspelling() {
    if !in_login_session() {
        eprintln!("skipped: not in a login session, so there is no spelling service");
        return;
    }
    let checker = Checker::system();
    let languages = checker.languages();
    if !languages.available {
        eprintln!("skipped: no spell checker on this computer");
        return;
    }
    let Some(english) = languages
        .languages
        .iter()
        .find(|l| l.tag == "en" || l.tag.starts_with("en-"))
    else {
        eprintln!("skipped: no English dictionary on this computer");
        return;
    };
    checker.set_language(Some(english.tag.clone()));
    let (sender, receiver) = mpsc::channel();
    checker.check(
        1,
        vec![Piece::plain("the garden in the mornning sun")],
        move |found| {
            let _ = sender.send(found);
        },
    );
    let found = receiver.recv_timeout(Duration::from_secs(20)).unwrap();
    let words: Vec<&str> = found[0].iter().map(|m| m.word.as_str()).collect();
    assert_eq!(words, ["mornning"]);
    assert!(
        found[0][0].suggestions.iter().any(|s| s == "morning"),
        "{:?}",
        found[0][0].suggestions
    );
}

/// Whether this runs in someone's login session: on a Mac, launchd's
/// manager for it is `Aqua`. Elsewhere, always.
fn in_login_session() -> bool {
    if !cfg!(target_os = "macos") {
        return true;
    }
    std::process::Command::new("launchctl")
        .arg("managername")
        .output()
        .is_ok_and(|out| String::from_utf8_lossy(&out.stdout).trim() == "Aqua")
}

//! The Linux installer: a Flatpak bundle, built with flatpak-builder from
//! `packaging/linux/net.tbcproductions.OpalPresenter.yml`.
//!
//! flatpak-builder must be installed, and able to run its sandbox (in a
//! container, that needs a privileged one). The runtime and SDK come from
//! Flathub, added for this user if need be.

use std::process::Command;

use super::{Context, fresh_dir, run};

const APP_ID: &str = "net.tbcproductions.OpalPresenter";
const FLATHUB: &str = "https://dl.flathub.org/repo/flathub.flatpakrepo";

pub fn dist(context: &Context) -> Result<(), String> {
    let manifest = context
        .root
        .join("packaging/linux")
        .join(format!("{APP_ID}.yml"));
    // flatpak-builder wants its state folder and the build folder on the
    // same filesystem, so both live in the cache.
    let build = context.cache.join("flatpak-build");
    let repo = context.cache.join("flatpak-repo");
    let state = context.cache.join("flatpak-builder");
    fresh_dir(&build)?;

    run(Command::new("flatpak").args([
        "remote-add",
        "--user",
        "--if-not-exists",
        "flathub",
        FLATHUB,
    ]))?;
    run(Command::new("flatpak-builder")
        .args(["--user", "--install-deps-from=flathub", "--force-clean"])
        .arg(format!("--state-dir={}", state.display()))
        .arg(format!("--repo={}", repo.display()))
        .arg(&build)
        .arg(&manifest))?;

    let bundle = context.artefact("linux-x86_64.flatpak");
    run(Command::new("flatpak")
        .arg("build-bundle")
        .arg(format!("--runtime-repo={FLATHUB}"))
        .arg(&repo)
        .arg(&bundle)
        .arg(APP_ID))?;
    println!("Wrote {}", bundle.display());
    Ok(())
}

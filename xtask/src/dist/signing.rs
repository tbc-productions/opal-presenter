//! Signing and notarising the macOS app.
//!
//! macOS opens a downloaded app without a warning only when it is signed
//! with a Developer ID certificate and Apple has notarised it. Both are set
//! up with environment variables, so a build without them still works:
//!
//! - `OPAL_SIGN_IDENTITY`: the certificate's name, or the start of it
//!   (`Developer ID Application`). Without it the app gets an ad-hoc
//!   signature, which Apple Silicon needs to run it at all.
//! - `OPAL_SIGN_KEYCHAIN`: the keychain the certificate is in, if not one
//!   macOS searches.
//! - `OPAL_NOTARY_PROFILE`: a profile saved with `notarytool
//!   store-credentials`; or `OPAL_NOTARY_KEY`, `OPAL_NOTARY_KEY_ID` and
//!   `OPAL_NOTARY_ISSUER`: an App Store Connect API key's file, its ID and
//!   its issuer. Without either the app is signed but not notarised.

use std::ffi::OsString;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::{describe, run};

/// How many `codesign`s run at once. Each file waits for a timestamp from
/// Apple, and there are hundreds.
const AT_ONCE: usize = 4;

/// How the app is signed.
pub enum Signing {
    /// Runs on the Mac that built it; others warn about it.
    AdHoc,
    /// With a Developer ID certificate, and perhaps notarised.
    DeveloperId {
        identity: OsString,
        keychain: Option<OsString>,
        /// The options that sign `notarytool` in.
        notary: Option<Vec<OsString>>,
    },
}

impl Signing {
    /// Reads the environment variables above. One that is empty counts as
    /// missing, as CI leaves secrets that aren't set.
    pub fn from_env() -> Result<Self, String> {
        Self::from_variables(|name| std::env::var_os(name).filter(|value| !value.is_empty()))
    }

    fn from_variables(variable: impl Fn(&str) -> Option<OsString>) -> Result<Self, String> {
        let notary = match (
            variable("OPAL_NOTARY_PROFILE"),
            variable("OPAL_NOTARY_KEY"),
            variable("OPAL_NOTARY_KEY_ID"),
            variable("OPAL_NOTARY_ISSUER"),
        ) {
            (Some(profile), None, None, None) => Some(vec!["--keychain-profile".into(), profile]),
            (None, Some(key), Some(id), Some(issuer)) => Some(vec![
                "--key".into(),
                key,
                "--key-id".into(),
                id,
                "--issuer".into(),
                issuer,
            ]),
            (None, None, None, None) => None,
            _ => {
                return Err("To notarise, set either OPAL_NOTARY_PROFILE, or all of \
                     OPAL_NOTARY_KEY, OPAL_NOTARY_KEY_ID and OPAL_NOTARY_ISSUER."
                    .to_owned());
            }
        };
        match variable("OPAL_SIGN_IDENTITY") {
            Some(identity) => Ok(Self::DeveloperId {
                identity,
                keychain: variable("OPAL_SIGN_KEYCHAIN"),
                notary,
            }),
            None if notary.is_some() => {
                Err("Only a signed app can be notarised: set OPAL_SIGN_IDENTITY.".to_owned())
            }
            None => Ok(Self::AdHoc),
        }
    }

    /// Signs the app and everything in it. Only the app's own program is
    /// given `entitlements`.
    pub fn sign_app(&self, app: &Path, entitlements: &Path) -> Result<(), String> {
        match self {
            Self::AdHoc => run(Command::new("codesign")
                .args(["--force", "--deep", "--sign", "-"])
                .arg(app))?,
            Self::DeveloperId { .. } => {
                // From the inside out: signing a bundle seals the
                // signatures of what is in it. `--deep` would miss the
                // libraries that aren't where macOS expects them, such as
                // GStreamer's plugins, and notarising refuses those.
                let mut code = Vec::new();
                find_code(app, &mut code)?;
                // Signing a bundle's own program signs the whole bundle, so
                // those come last.
                let framework = app.join("Contents/Frameworks/GStreamer.framework/Versions/1.0");
                let programs = [
                    app.join("Contents/MacOS/opal-presenter"),
                    framework.join("GStreamer"),
                ];
                code.retain(|path| !programs.contains(path));
                std::thread::scope(|scope| {
                    let signers: Vec<_> = code
                        .chunks(code.len().div_ceil(AT_ONCE).max(1))
                        .map(|files| scope.spawn(move || run(self.codesign().args(files))))
                        .collect();
                    signers.into_iter().try_for_each(|signer| {
                        signer
                            .join()
                            .unwrap_or_else(|_| Err("Signing stopped early.".to_owned()))
                    })
                })?;
                run(self.codesign().arg(&framework))?;
                run(self
                    .codesign()
                    .arg("--entitlements")
                    .arg(entitlements)
                    .arg(app))?;
            }
        }
        run(Command::new("codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(app))
    }

    /// Signs the disk image. An ad-hoc signature would add nothing.
    pub fn sign_dmg(&self, dmg: &Path) -> Result<(), String> {
        match self {
            Self::AdHoc => Ok(()),
            Self::DeveloperId { .. } => run(self.codesign().arg(dmg)),
        }
    }

    /// A `codesign` that signs with the certificate, the hardened runtime
    /// and Apple's timestamp, all of which notarising asks for.
    fn codesign(&self) -> Command {
        let mut command = Command::new("codesign");
        command.args(["--force", "--options", "runtime", "--timestamp"]);
        if let Self::DeveloperId {
            identity, keychain, ..
        } = self
        {
            command.arg("--sign").arg(identity);
            if let Some(keychain) = keychain {
                command.arg("--keychain").arg(keychain);
            }
        }
        command
    }

    /// Has Apple notarise `item` (the app or the disk image), if that is
    /// set up, and staples the ticket to it, so it opens on a Mac that is
    /// offline too. `stage` is a folder for the copy that is sent.
    pub fn notarise(&self, item: &Path, stage: &Path) -> Result<(), String> {
        let Self::DeveloperId {
            notary: Some(notary),
            ..
        } = self
        else {
            return Ok(());
        };
        // An app is a folder, so it is sent zipped.
        let zip = stage.join("notarise.zip");
        let sent = if item.is_dir() {
            run(Command::new("ditto")
                .args(["-c", "-k", "--keepParent"])
                .arg(item)
                .arg(&zip))?;
            zip.as_path()
        } else {
            item
        };
        println!("==> notarytool submit {} (takes minutes)", sent.display());
        let output = Command::new("xcrun")
            .args(["notarytool", "submit", "--wait", "--timeout", "1h"])
            .args(["--output-format", "json"])
            .args(notary)
            .arg(sent)
            .stderr(Stdio::inherit())
            .output()
            .map_err(|error| format!("Couldn't run notarytool: {error}"))?;
        if zip.exists() {
            fs::remove_file(&zip).map_err(|error| describe(&zip, &error))?;
        }
        // notarytool can succeed when Apple says no: only the status tells.
        let answer = String::from_utf8_lossy(&output.stdout);
        let (id, status) = read_answer(&answer);
        if status.as_deref() != Some("Accepted") {
            if let Some(id) = id {
                // Apple's reasons, file by file.
                run(Command::new("xcrun")
                    .args(["notarytool", "log"])
                    .args(notary)
                    .arg(id))?;
            }
            return Err(format!(
                "Apple didn't notarise {} ({}).",
                item.display(),
                status.unwrap_or_else(|| answer.trim().to_owned())
            ));
        }
        run(Command::new("xcrun").args(["stapler", "staple"]).arg(item))
    }
}

/// The submission's ID and status in `notarytool`'s JSON.
fn read_answer(answer: &str) -> (Option<String>, Option<String>) {
    let answer: serde_json::Value = serde_json::from_str(answer).unwrap_or_default();
    let text = |key: &str| answer[key].as_str().map(str::to_owned);
    (text("id"), text("status"))
}

/// Adds every program and library in `folder` to `code`.
/// Links are left out: what they lead to is found by itself.
fn find_code(folder: &Path, code: &mut Vec<PathBuf>) -> Result<(), String> {
    let mut files = Vec::new();
    for entry in fs::read_dir(folder).map_err(|error| describe(folder, &error))? {
        let entry = entry.map_err(|error| describe(folder, &error))?;
        let path = entry.path();
        let kind = entry.file_type().map_err(|error| describe(&path, &error))?;
        if kind.is_dir() {
            find_code(&path, code)?;
        } else if kind.is_file() && is_code(&path)? {
            files.push(path);
        }
    }
    files.sort();
    code.append(&mut files);
    Ok(())
}

/// Whether `path` is a 64-bit Mach-O file, by its first bytes. (`dist`
/// thins universal ones first.)
fn is_code(path: &Path) -> Result<bool, String> {
    let mut magic = [0; 4];
    let mut file = fs::File::open(path).map_err(|error| describe(path, &error))?;
    Ok(file.read_exact(&mut magic).is_ok() && magic == [0xCF, 0xFA, 0xED, 0xFE])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signing(variables: &[(&str, &str)]) -> Result<Signing, String> {
        Signing::from_variables(|name| {
            variables
                .iter()
                .find(|(variable, _)| *variable == name)
                .map(|(_, value)| value.into())
        })
    }

    #[test]
    fn builds_without_a_certificate_are_ad_hoc() {
        assert!(matches!(signing(&[]), Ok(Signing::AdHoc)));
    }

    #[test]
    fn a_certificate_alone_signs_without_notarising() {
        assert!(matches!(
            signing(&[("OPAL_SIGN_IDENTITY", "Developer ID Application")]),
            Ok(Signing::DeveloperId { notary: None, .. })
        ));
    }

    #[test]
    fn half_set_up_notarising_is_refused() {
        let identity = ("OPAL_SIGN_IDENTITY", "Developer ID Application");
        assert!(signing(&[identity, ("OPAL_NOTARY_KEY", "key.p8")]).is_err());
        assert!(signing(&[("OPAL_NOTARY_PROFILE", "opal")]).is_err());
        assert!(matches!(
            signing(&[identity, ("OPAL_NOTARY_PROFILE", "opal")]),
            Ok(Signing::DeveloperId {
                notary: Some(_),
                ..
            })
        ));
    }

    #[test]
    fn apples_answer_is_read() {
        assert_eq!(
            read_answer(r#"{"id":"1f2e","status":"Invalid","message":"Processing complete"}"#),
            (Some("1f2e".to_owned()), Some("Invalid".to_owned()))
        );
        assert_eq!(read_answer("no network"), (None, None));
    }
}

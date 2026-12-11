//! `cargo opal-plugin`: makes Opal Presenter plugins.
//!
//! ```text
//! cargo opal-plugin new <folder> --id <id> [--name <name>] [--no-code]
//! cargo opal-plugin build [<folder>]
//! cargo opal-plugin pack [<folder>] [--out <file>] [--key <secret key>]
//! cargo opal-plugin keygen <name>
//! cargo opal-plugin sign <plugin file> --key <secret key>
//! ```
//!
//! A secret key made with `OPAL_PLUGIN_KEY_PASSWORD` set is encrypted with
//! it, and signing with it needs it set again. Keep the secret key safe:
//! Opal remembers the key a plugin was signed with, and flags an update
//! signed with another.

use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use opal_plugins::signing::{Digest, PUBLIC_KEY_FILE, SIGNATURE_FILE};

/// The Opal version plugins are checked against.
const OPAL_VERSION: &str = env!("CARGO_PKG_VERSION");
/// The environment variable holding a secret key's password.
const PASSWORD: &str = "OPAL_PLUGIN_KEY_PASSWORD";

const USAGE: &str = "\
Makes Opal Presenter plugins.

  cargo opal-plugin new <folder> --id <id> [--name <name>] [--no-code]
  cargo opal-plugin build [<folder>]
  cargo opal-plugin pack [<folder>] [--out <file>] [--key <secret key>]
  cargo opal-plugin keygen <name>
  cargo opal-plugin sign <plugin file> --key <secret key>

A key made with OPAL_PLUGIN_KEY_PASSWORD set is encrypted with it.";

fn main() -> ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // Run as `cargo opal-plugin`, cargo passes the subcommand's name first.
    if args.first().is_some_and(|first| first == "opal-plugin") {
        args.remove(0);
    }
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("error: {problem}");
            ExitCode::FAILURE
        }
    }
}

/// The arguments: words, and `--flag value` options.
struct Args {
    words: Vec<String>,
    options: Vec<(String, Option<String>)>,
}

impl Args {
    fn read(args: &[String], switches: &[&str]) -> Self {
        let mut words = Vec::new();
        let mut options = Vec::new();
        let mut rest = args.iter();
        while let Some(arg) = rest.next() {
            if let Some(name) = arg.strip_prefix("--") {
                let value = if switches.contains(&name) {
                    None
                } else {
                    rest.next().cloned()
                };
                options.push((name.to_owned(), value));
            } else {
                words.push(arg.clone());
            }
        }
        Self { words, options }
    }

    fn option(&self, name: &str) -> Option<&str> {
        self.options
            .iter()
            .find(|(found, _)| found == name)
            .and_then(|(_, value)| value.as_deref())
    }

    fn switch(&self, name: &str) -> bool {
        self.options.iter().any(|(found, _)| found == name)
    }

    fn folder(&self) -> PathBuf {
        self.words
            .first()
            .map_or_else(|| PathBuf::from("."), PathBuf::from)
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let Some((command, rest)) = args.split_first() else {
        println!("{USAGE}");
        return Ok(());
    };
    match command.as_str() {
        "new" => {
            let args = Args::read(rest, &["no-code"]);
            let folder = args.words.first().ok_or("say which folder to make it in")?;
            let id = args
                .option("id")
                .ok_or("give its id: --id org.example.tools")?;
            let name = args
                .option("name")
                .map_or_else(|| title_from(id), ToOwned::to_owned);
            if !opal_plugins::manifest::is_reverse_dns(id) {
                return Err(format!(
                    "`{id}` must be reverse-DNS, such as `org.example.tools`"
                ));
            }
            opal_plugins::authoring::scaffold(
                Path::new(folder),
                id,
                &name,
                !args.switch("no-code"),
            )
            .map_err(|error| format!("{folder}: {error}"))?;
            println!("Made {name} in {folder}.");
            Ok(())
        }
        "build" => build(&Args::read(rest, &[]).folder()).map(|wasm| {
            println!("Built {}.", wasm.display());
        }),
        "pack" => {
            let args = Args::read(rest, &[]);
            let folder = args.folder();
            let out = args
                .option("out")
                .map_or_else(|| default_file(&folder), PathBuf::from);
            let key = args.option("key").map(read_secret_key).transpose()?;
            pack(&folder, &out, key.as_ref())?;
            println!("Packed {}.", out.display());
            Ok(())
        }
        "keygen" => {
            let args = Args::read(rest, &[]);
            let name = args
                .words
                .first()
                .ok_or("give the key a name, such as `publisher`")?;
            keygen(Path::new(name))?;
            println!("Made {name}.key (keep it safe and private) and {name}.pub.");
            Ok(())
        }
        "sign" => {
            let args = Args::read(rest, &[]);
            let file = args.words.first().ok_or("say which plugin file to sign")?;
            let key = read_secret_key(
                args.option("key")
                    .ok_or("give the secret key: --key <file>")?,
            )?;
            sign_file(Path::new(file), &key)?;
            println!("Signed {file}.");
            Ok(())
        }
        "help" | "--help" | "-h" => {
            println!("{USAGE}");
            Ok(())
        }
        other => Err(format!("there's no `{other}` command\n\n{USAGE}")),
    }
}

/// `org.example.service-notes` → “Service notes”.
fn title_from(id: &str) -> String {
    let last = id.rsplit('.').next().unwrap_or(id).replace(['-', '_'], " ");
    let mut chars = last.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// `<folder>/<id>-<version>.opalplugin`.
fn default_file(folder: &Path) -> PathBuf {
    let manifest = std::fs::read_to_string(folder.join("manifest.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok());
    let part = |key: &str| {
        manifest
            .as_ref()
            .and_then(|manifest| manifest[key].as_str().map(ToOwned::to_owned))
    };
    let name = match (part("id"), part("version")) {
        (Some(id), Some(version)) => format!("{id}-{version}.opalplugin"),
        _ => "plugin.opalplugin".to_owned(),
    };
    folder.join(name)
}

fn cargo() -> std::process::Command {
    std::process::Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
}

/// Builds the plugin's code for `wasm32-wasip2` and puts it in the folder
/// as `plugin.wasm`.
fn build(folder: &Path) -> Result<PathBuf, String> {
    let manifest = folder
        .join("Cargo.toml")
        .canonicalize()
        .map_err(|_| format!("{} has no Cargo.toml", folder.display()))?;
    let metadata = cargo()
        .args([
            "metadata",
            "--format-version",
            "1",
            "--no-deps",
            "--manifest-path",
        ])
        .arg(&manifest)
        .output()
        .map_err(|error| format!("cargo can't run: {error}"))?;
    if !metadata.status.success() {
        return Err(String::from_utf8_lossy(&metadata.stderr).into_owned());
    }
    let metadata: serde_json::Value = serde_json::from_slice(&metadata.stdout)
        .map_err(|error| format!("cargo metadata can't be read: {error}"))?;
    let package = metadata["packages"]
        .as_array()
        .and_then(|packages| {
            packages.iter().find(|package| {
                package["manifest_path"]
                    .as_str()
                    .is_some_and(|path| Path::new(path) == manifest)
            })
        })
        .ok_or("Cargo.toml has no package")?;
    let name = package["name"].as_str().unwrap_or_default().to_owned();
    let target = PathBuf::from(metadata["target_directory"].as_str().unwrap_or("target"));
    let status = cargo()
        .args([
            "build",
            "--release",
            "--target",
            "wasm32-wasip2",
            "-p",
            &name,
            "--manifest-path",
        ])
        .arg(&manifest)
        .status()
        .map_err(|error| format!("cargo can't run: {error}"))?;
    if !status.success() {
        return Err(
            "the code didn't build (is the target installed? `rustup target add wasm32-wasip2`)"
                .into(),
        );
    }
    let built = target
        .join("wasm32-wasip2/release")
        .join(format!("{}.wasm", name.replace('-', "_")));
    let wasm = folder.join(opal_plugins::package::CODE_FILE);
    std::fs::copy(&built, &wasm).map_err(|error| format!("{}: {error}", built.display()))?;
    Ok(wasm)
}

/// A secret key, with its public key.
struct Key {
    secret: minisign::SecretKey,
    public: minisign::PublicKey,
}

fn read_secret_key(path: &str) -> Result<Key, String> {
    let text = std::fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))?;
    let boxed = minisign::SecretKeyBox::from_string(&text)
        .map_err(|error| format!("{path} isn't a secret key: {error}"))?;
    let secret = match std::env::var(PASSWORD) {
        Ok(password) => boxed.into_secret_key(Some(password)),
        Err(_) => boxed.into_unencrypted_secret_key(),
    }
    .map_err(|error| format!("{path} can't be opened (is {PASSWORD} right?): {error}"))?;
    let public = minisign::PublicKey::from_secret_key(&secret)
        .map_err(|error| format!("{path}: {error}"))?;
    Ok(Key { secret, public })
}

/// Makes `<name>.key` and `<name>.pub`, refusing to replace either.
fn keygen(name: &Path) -> Result<(), String> {
    let secret_file = name.with_extension("key");
    let public_file = name.with_extension("pub");
    for file in [&secret_file, &public_file] {
        if file.exists() {
            return Err(format!("{} already exists", file.display()));
        }
    }
    let pair = match std::env::var(PASSWORD) {
        Ok(password) => minisign::KeyPair::generate_encrypted_keypair(
            minisign::KeyAlgorithm::Ed25519,
            Some(password),
        ),
        Err(_) => minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519),
    }
    .map_err(|error| error.to_string())?;
    let secret = pair
        .sk
        .to_box(None)
        .map_err(|error| error.to_string())?
        .to_string();
    let public = pair
        .pk
        .to_box()
        .map_err(|error| error.to_string())?
        .to_string();
    std::fs::write(&secret_file, secret)
        .map_err(|error| format!("{}: {error}", secret_file.display()))?;
    std::fs::write(&public_file, public)
        .map_err(|error| format!("{}: {error}", public_file.display()))?;
    Ok(())
}

/// The public key and signature texts for `digest`.
fn signature(key: &Key, digest: &Digest) -> Result<(String, String), String> {
    let signature = minisign::sign(
        Some(&key.public),
        &key.secret,
        digest.text().as_bytes(),
        None,
        None,
    )
    .map_err(|error| error.to_string())?;
    let public = key
        .public
        .to_box()
        .map_err(|error| error.to_string())?
        .to_string();
    Ok((public, signature.to_string()))
}

/// Checks the plugin in `folder` and packs it, signed with `key` if given.
fn pack(folder: &Path, out: &Path, key: Option<&Key>) -> Result<(), String> {
    let problems = opal_plugins::authoring::validate(folder, OPAL_VERSION);
    if !problems.is_empty() {
        return Err(format!(
            "the plugin has problems:\n  {}",
            problems.join("\n  ")
        ));
    }
    let signed = match key {
        Some(key) => {
            let digest =
                opal_plugins::authoring::digest(folder).map_err(|error| error.to_string())?;
            Some(signature(key, &digest)?)
        }
        None => None,
    };
    opal_plugins::authoring::pack(
        folder,
        out,
        signed
            .as_ref()
            .map(|(public, signature)| (public.as_str(), signature.as_str())),
    )
    .map_err(|error| format!("{}: {error}", out.display()))
}

/// Signs a packed plugin file in place, replacing any signature it had.
fn sign_file(file: &Path, key: &Key) -> Result<(), String> {
    let failed = |error: &dyn std::fmt::Display| format!("{}: {error}", file.display());
    let mut archive = zip::ZipArchive::new(std::fs::File::open(file).map_err(|e| failed(&e))?)
        .map_err(|e| failed(&e))?;
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    let mut digest = Digest::default();
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|e| failed(&e))?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().map_err(|e| failed(&e))?.into_owned();
        if name == PUBLIC_KEY_FILE || name == SIGNATURE_FILE {
            continue;
        }
        let mut bytes = Vec::new();
        entry.read_to_end(&mut bytes).map_err(|e| failed(&e))?;
        digest
            .add(&name, bytes.as_slice())
            .map_err(|e| failed(&e))?;
        entries.push((name, bytes));
    }
    let (public, signature) = signature(key, &digest)?;
    entries.push((PUBLIC_KEY_FILE.to_owned(), public.into_bytes()));
    entries.push((SIGNATURE_FILE.to_owned(), signature.into_bytes()));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut zip = zip::ZipWriter::new(std::fs::File::create(file).map_err(|e| failed(&e))?);
    for (name, bytes) in entries {
        zip.start_file(name, options).map_err(|e| failed(&e))?;
        zip.write_all(&bytes).map_err(|e| failed(&e))?;
    }
    zip.finish().map_err(|e| failed(&e))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_come_from_ids() {
        assert_eq!(title_from("org.example.service-notes"), "Service notes");
        assert_eq!(title_from("org.example.x"), "X");
    }
}

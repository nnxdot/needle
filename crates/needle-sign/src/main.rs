//! needle-sign: signs a release's SHA256SUMS.txt for Needle's updater, with SLH-DSA-SHA2-256s
//! (FIPS 205). The private key stays in a file outside the repository and is never printed.
//! See UPDATE-SIGNING.md.
//!
//! ```text
//! needle-sign new-key [FOLDER]             make a key pair (default ~/.needle-update-key)
//! needle-sign public [--key FILE]          the public key, as the line for UPDATE_KEYS
//! needle-sign sign SHA256SUMS.txt [--key FILE]   write SHA256SUMS.txt.sig
//! needle-sign verify SHA256SUMS.txt [SIG] [--public HEX]   check it as Needle will
//! ```
use anyhow::{Context, Result, bail};
use fips205::{
    slh_dsa_sha2_256s::{PK_LEN, PrivateKey, SK_LEN},
    traits::{SerDes, Signer},
};
use needle_core::update;
use std::path::{Path, PathBuf};
use zeroize::Zeroize;

const PRIVATE_FILE: &str = "update-key.private";
const PUBLIC_FILE: &str = "update-key.public";
const PRIVATE_HEADER: &str = "Needle update signing key: PRIVATE. Never share it, never commit it.";

fn main() {
    if let Err(error) = run(std::env::args().skip(1).collect()) {
        eprintln!("needle-sign: {error:#}");
        std::process::exit(1);
    }
}

fn run(args: Vec<String>) -> Result<()> {
    let option = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let plain: Vec<&String> = {
        let mut skip = false;
        args.iter()
            .filter(|a| {
                if skip {
                    skip = false;
                    return false;
                }
                if a.starts_with("--") {
                    skip = true;
                    return false;
                }
                true
            })
            .collect()
    };
    let key_file = || {
        option("--key")
            .map(PathBuf::from)
            .unwrap_or_else(|| default_folder().join(PRIVATE_FILE))
    };
    match plain.first().map(|s| s.as_str()) {
        Some("new-key") => new_key(
            &plain
                .get(1)
                .map(PathBuf::from)
                .unwrap_or_else(default_folder),
        ),
        Some("public") => {
            let public = read_private(&key_file())?.get_public_key().into_bytes();
            print_public(&public);
            Ok(())
        }
        Some("sign") => sign(Path::new(plain.get(1).context("Name the SHA256SUMS.txt to sign")?), &key_file()),
        Some("verify") => {
            let list = Path::new(plain.get(1).context("Name the SHA256SUMS.txt to check")?);
            let signature = plain
                .get(2)
                .map(PathBuf::from)
                .unwrap_or_else(|| signature_path(list));
            verify(list, &signature, option("--public").as_deref())
        }
        _ => bail!(
            "usage: needle-sign new-key [FOLDER] | public [--key FILE] | sign SHA256SUMS.txt [--key FILE] | verify SHA256SUMS.txt [SIG] [--public HEX]"
        ),
    }
}

/// `~/.needle-update-key` (on Windows `%USERPROFILE%\.needle-update-key`).
fn default_folder() -> PathBuf {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .unwrap_or_default();
    home.join(".needle-update-key")
}

fn signature_path(list: &Path) -> PathBuf {
    let mut name = list.as_os_str().to_owned();
    name.push(".sig");
    PathBuf::from(name)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn print_public(public: &[u8]) {
    println!("Public key {} (SLH-DSA-SHA2-256s):", update::key_id(public));
    println!("{}", hex(public));
    println!("Line for UPDATE_KEYS in crates/needle-core/src/update.rs:");
    println!("    \"{}\",", hex(public));
}

/// A new key pair in `folder`, which must not hold one yet.
fn new_key(folder: &Path) -> Result<()> {
    let private_path = folder.join(PRIVATE_FILE);
    if private_path.exists() {
        bail!(
            "{} already holds a key. Move it away first: a new key cannot sign for Needles that trust the old one.",
            folder.display()
        );
    }
    std::fs::create_dir_all(folder)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))?;
    }
    let (public, private) = fips205::slh_dsa_sha2_256s::try_keygen()
        .map_err(|e| anyhow::anyhow!("Could not make a key: {e}"))?;
    let public = public.into_bytes();
    let mut secret = private.into_bytes();
    let mut text = format!(
        "{PRIVATE_HEADER}\nalgorithm: SLH-DSA-SHA2-256s\nkey: {}\nprivate: {}\n",
        update::key_id(&public),
        hex(&secret)
    );
    secret.zeroize();
    let written = write_private(&private_path, &text);
    text.zeroize();
    written?;
    std::fs::write(
        folder.join(PUBLIC_FILE),
        format!("{}\n{}\n", update::key_id(&public), hex(&public)),
    )?;
    println!("Made a new key pair in {}.", folder.display());
    println!("Back up {PRIVATE_FILE} now (see UPDATE-SIGNING.md): without it, no update can be signed.");
    print_public(&public);
    Ok(())
}

fn write_private(path: &Path, text: &str) -> Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(path)
        .with_context(|| format!("Could not make {}", path.display()))?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    Ok(())
}

fn read_private(path: &Path) -> Result<PrivateKey> {
    let mut text = std::fs::read_to_string(path)
        .with_context(|| format!("Could not read the private key at {}", path.display()))?;
    let parsed = (|| {
        let line = text.lines().find_map(|l| l.strip_prefix("private:"))?;
        let line = line.trim();
        if line.len() != SK_LEN * 2 {
            return None;
        }
        let mut bytes = [0u8; SK_LEN];
        for (i, byte) in bytes.iter_mut().enumerate() {
            *byte = u8::from_str_radix(line.get(i * 2..i * 2 + 2)?, 16).ok()?;
        }
        Some(bytes)
    })();
    text.zeroize();
    // The error never shows the file's text.
    let mut bytes = parsed.context("That file does not hold a Needle update signing key")?;
    let key = PrivateKey::try_from_bytes(bytes)
        .map_err(|_| anyhow::anyhow!("That file does not hold a valid signing key"));
    bytes.zeroize();
    key
}

fn sign(list_path: &Path, key_path: &Path) -> Result<()> {
    let list = std::fs::read(list_path)
        .with_context(|| format!("Could not read {}", list_path.display()))?;
    if std::str::from_utf8(&list).is_err() || update::expected_hash_count(&list) == 0 {
        bail!("{} is not a SHA256SUMS list", list_path.display());
    }
    let key = read_private(key_path)?;
    let public: [u8; PK_LEN] = key.get_public_key().into_bytes();
    let signature = key
        .try_sign(&list, update::SIGNATURE_CONTEXT, true)
        .map_err(|e| anyhow::anyhow!("Could not sign: {e}"))?;
    let text = update::signature_text(&public, &signature);
    // Checked as the updater will, before it is written.
    update::verify_list(&list, text.as_bytes(), &[public])?;
    let out = signature_path(list_path);
    std::fs::write(&out, &text)?;
    println!(
        "Signed {} with key {}: {}",
        list_path.display(),
        update::key_id(&public),
        out.display()
    );
    if !update::parse_keys(update::UPDATE_KEYS).contains(&public) {
        println!(
            "NOTE: this key is not in UPDATE_KEYS (crates/needle-core/src/update.rs), so Needle will refuse this signature."
        );
    }
    Ok(())
}

fn verify(list_path: &Path, signature_path: &Path, public: Option<&str>) -> Result<()> {
    let list = std::fs::read(list_path)
        .with_context(|| format!("Could not read {}", list_path.display()))?;
    let signature = std::fs::read(signature_path)
        .with_context(|| format!("Could not read {}", signature_path.display()))?;
    let keys = match public {
        Some(hex) => update::parse_keys(&[hex]),
        None => update::parse_keys(update::UPDATE_KEYS),
    };
    if keys.is_empty() {
        bail!("No public key to check with (UPDATE_KEYS is empty; give one with --public)");
    }
    update::verify_list(&list, &signature, &keys)?;
    println!("Good signature on {}.", list_path.display());
    Ok(())
}

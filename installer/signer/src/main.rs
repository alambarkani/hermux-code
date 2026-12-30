//! Creates the key pair for updates and signs releases with it.

mod keys;

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};

const USAGE: &str = "Usage:
  release-signer create-key <file for the private key>
  release-signer sign <file>

Signing reads the private key and its password from the environment variables
HERMUX_SIGNING_KEY and HERMUX_SIGNING_PASSWORD.";

fn main() -> Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let public_key_file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../update-key.pub");
    match arguments.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["create-key", private_key_file] => {
            // Without a password given here, the library asks for one.
            keys::create(Path::new(private_key_file), &public_key_file, None)?;
            println!("The private key is in {private_key_file}. Keep a copy of it and of the password.");
            println!("The public key is in installer/update-key.pub, which has to be committed.");
        }
        ["sign", file] => {
            let private_key = secret("HERMUX_SIGNING_KEY")?;
            let password = secret("HERMUX_SIGNING_PASSWORD")?;
            let signature_file = PathBuf::from(format!("{file}.minisig"));
            let signature = keys::sign(Path::new(file), &private_key, password, &public_key_file)?;
            std::fs::write(&signature_file, signature)?;
            println!("Signed {file}.");
        }
        _ => bail!("{USAGE}"),
    }
    Ok(())
}

fn secret(name: &str) -> Result<String> {
    let value = std::env::var(name).unwrap_or_default();
    // Secrets that were set from a file or a pipe can end with a line break.
    let value = value.trim_end_matches(['\r', '\n']);
    if value.is_empty() {
        bail!("{name} is not set.");
    }
    Ok(value.to_owned())
}

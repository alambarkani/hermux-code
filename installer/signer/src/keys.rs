use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::Path;

use anyhow::{Context, Result, ensure};
use minisign::{KeyAlgorithm, KeyPair, PublicKey, PublicKeyBox, SecretKeyBox};

/// Asks for a password if none is given. Never replaces an existing key, because installed copies
/// only accept updates that are signed with the one they know.
pub fn create(private_key_file: &Path, public_key_file: &Path, password: Option<String>) -> Result<()> {
    ensure!(
        read_public_key(public_key_file).is_err(),
        "{} already contains a key.",
        public_key_file.display()
    );
    ensure!(!private_key_file.exists(), "{} already exists.", private_key_file.display());

    let pair = KeyPair::generate_encrypted_keypair(KeyAlgorithm::default(), password)?;
    let private_key = pair.sk.to_box(Some("HermuxCode updates, private key"))?;
    let has_empty_password = SecretKeyBox::from_string(&private_key.to_string())?
        .into_secret_key(Some(String::new()))
        .is_ok();
    ensure!(!has_empty_password, "The password must not be empty.");

    if let Some(folder) = private_key_file.parent() {
        fs::create_dir_all(folder)?;
    }
    create_new(private_key_file)?.write_all(private_key.to_string().as_bytes())?;
    fs::write(public_key_file, pair.pk.to_box()?.to_string())?;
    Ok(())
}

/// Returns the signature of the file, after making sure that installed copies will accept it.
pub fn sign(file: &Path, private_key: &str, password: String, public_key_file: &Path) -> Result<String> {
    let public_key = read_public_key(public_key_file)
        .with_context(|| format!("{} contains no key", public_key_file.display()))?;
    let private_key = SecretKeyBox::from_string(private_key)?.into_secret_key(Some(password))?;
    ensure!(
        PublicKey::from_secret_key(&private_key)? == public_key,
        "The private key does not belong to {}.",
        public_key_file.display()
    );
    let content = File::open(file).with_context(|| format!("{} cannot be read", file.display()))?;
    Ok(minisign::sign(Some(&public_key), &private_key, content, None, None)?.to_string())
}

fn read_public_key(file: &Path) -> Result<PublicKey> {
    Ok(PublicKeyBox::from_string(&fs::read_to_string(file)?)?.into_public_key()?)
}

fn create_new(file: &Path) -> Result<File> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(file)
        .with_context(|| format!("{} cannot be created", file.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_right_key_and_password_can_sign() {
        let folder = tempfile::tempdir().unwrap();
        let path = |name: &str| folder.path().join(name);
        let password = || "correct".to_owned();
        fs::write(path("public"), "untrusted comment: placeholder\n").unwrap();
        fs::write(path("file"), "content").unwrap();

        assert!(create(&path("empty"), &path("public"), Some(String::new())).is_err());
        assert!(!path("empty").exists());
        create(&path("private"), &path("public"), Some(password())).unwrap();
        create(&path("other"), &path("other public"), Some(password())).unwrap();
        assert!(create(&path("third"), &path("public"), Some(password())).is_err());

        let private_key = fs::read_to_string(path("private")).unwrap();
        let other_key = fs::read_to_string(path("other")).unwrap();
        assert!(sign(&path("file"), &private_key, password(), &path("public")).is_ok());
        assert!(sign(&path("file"), &private_key, "wrong".to_owned(), &path("public")).is_err());
        assert!(sign(&path("file"), &other_key, password(), &path("public")).is_err());
    }
}

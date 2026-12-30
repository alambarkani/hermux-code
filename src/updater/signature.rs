use minisign_verify::{PublicKey, Signature};

/// Belongs to the private key that signs releases. Created by `installer/signer`.
pub const OFFICIAL_PUBLIC_KEY: &str = include_str!("../../installer/update-key.pub");

/// Makes sure that the content was signed with the private key that belongs to the public one.
pub fn verify(content: &[u8], signature: &str, public_key: &str) -> Result<(), String> {
    let public_key =
        PublicKey::decode(public_key).map_err(|_| "This copy has no key to check updates with.".to_owned())?;
    Signature::decode(signature)
        .and_then(|signature| public_key.verify(content, &signature, false))
        .map_err(|_| "The signature of the update is wrong.".to_owned())
}

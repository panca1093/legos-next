//! Secrets at rest, sealed with the key of this node.

use std::path::Path;

use domain::{Error, Result};

fn key(data: &Path) -> Result<ring::aead::LessSafeKey> {
    let key = std::fs::read(data.join("secret.key")).map_err(|_| Error::internal())?;
    let key = ring::aead::UnboundKey::new(&ring::aead::CHACHA20_POLY1305, &key)
        .map_err(|_| Error::internal())?;
    Ok(ring::aead::LessSafeKey::new(key))
}

/// Seals a secret of this node. `bound_to` must be the same to open it again.
pub fn seal(data: &Path, bound_to: &str, plaintext: &str) -> Result<String> {
    use base64::Engine as _;
    use ring::aead::{Aad, Nonce};
    let mut nonce = [0_u8; 12];
    getrandom::fill(&mut nonce).map_err(|_| Error::internal())?;
    let mut ciphertext = plaintext.as_bytes().to_vec();
    key(data)?
        .seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(bound_to),
            &mut ciphertext,
        )
        .map_err(|_| Error::internal())?;
    Ok(base64::engine::general_purpose::STANDARD.encode([nonce.as_slice(), &ciphertext].concat()))
}

pub fn open(data: &Path, bound_to: &str, sealed: &str) -> Result<String> {
    use base64::Engine as _;
    use ring::aead::{Aad, Nonce};
    let mut ciphertext = base64::engine::general_purpose::STANDARD
        .decode(sealed)
        .map_err(|_| Error::internal())?;
    let (nonce, body) = ciphertext
        .split_at_mut_checked(12)
        .ok_or_else(Error::internal)?;
    let nonce = Nonce::try_assume_unique_for_key(nonce).map_err(|_| Error::internal())?;
    let plaintext = key(data)?
        .open_in_place(nonce, Aad::from(bound_to), body)
        .map_err(|_| Error::internal())?;
    String::from_utf8(plaintext.to_vec()).map_err(|_| Error::internal())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credentials_are_authenticated_and_bound_to_server() {
        let data = tempfile::tempdir().unwrap();
        std::fs::write(data.path().join("secret.key"), [4_u8; 32]).unwrap();
        let sealed = seal(data.path(), "mcs_a", "Bearer example").unwrap();
        assert!(!sealed.contains("example"));
        assert_eq!(
            open(data.path(), "mcs_a", &sealed).unwrap(),
            "Bearer example"
        );
        assert!(open(data.path(), "mcs_b", &sealed).is_err());
    }
}

//! The recovery key: a second way to unwrap the data key, meant to be written
//! down on paper and used when the passphrase is forgotten.
//!
//! It is 256 random bits, so unlike a passphrase it needs no slow hashing: the
//! wrapping key is derived from it with HKDF. It is shown as 14 groups of four
//! characters (Crockford base32) and carries a 3-byte checksum, so a typo is
//! reported as a typo and not as "wrong key".

use hkdf::Hkdf;
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::{Error, Result};

const SECRET_LEN: usize = 32;
const CHECK_LEN: usize = 3;
const ENCODED_CHARS: usize = (SECRET_LEN + CHECK_LEN) * 8 / 5;
const GROUP: usize = 4;
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
const WRAP_KEY_INFO: &[u8] = b"horus/v1/recovery-wrap";
const CHECK_DOMAIN: &[u8] = b"horus/v1/recovery-check";

/// Zeroed on drop.
pub struct RecoveryKey(Zeroizing<[u8; SECRET_LEN]>);

impl std::fmt::Debug for RecoveryKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RecoveryKey(<redacted>)")
    }
}

impl RecoveryKey {
    pub(super) fn generate() -> Self {
        let mut secret = Zeroizing::new([0u8; SECRET_LEN]);
        rand::fill(&mut secret[..]);
        Self(secret)
    }

    /// The key that wraps the data key.
    pub(super) fn wrap_key(&self) -> Result<Zeroizing<[u8; 32]>> {
        let mut out = Zeroizing::new([0u8; 32]);
        Hkdf::<Sha256>::new(None, &self.0[..])
            .expand(WRAP_KEY_INFO, &mut out[..])
            .map_err(|_| Error::Crypto("recovery key derivation failed"))?;
        Ok(out)
    }

    fn checksum(secret: &[u8]) -> [u8; CHECK_LEN] {
        let digest = Sha256::new()
            .chain_update(CHECK_DOMAIN)
            .chain_update(secret)
            .finalize();
        [digest[0], digest[1], digest[2]]
    }

    /// The text to show the user once: `XXXX-XXXX-…`, 14 groups.
    pub fn to_text(&self) -> Zeroizing<String> {
        let mut bytes = Zeroizing::new([0u8; SECRET_LEN + CHECK_LEN]);
        bytes[..SECRET_LEN].copy_from_slice(&self.0[..]);
        bytes[SECRET_LEN..].copy_from_slice(&Self::checksum(&self.0[..]));

        let mut text = Zeroizing::new(String::with_capacity(ENCODED_CHARS + ENCODED_CHARS / GROUP));
        let (mut buffer, mut bits) = (0u32, 0u32);
        let mut written = 0;
        for &byte in bytes.iter() {
            buffer = (buffer << 8) | u32::from(byte);
            bits += 8;
            while bits >= 5 {
                bits -= 5;
                if written > 0 && written % GROUP == 0 {
                    text.push('-');
                }
                text.push(char::from(ALPHABET[((buffer >> bits) & 31) as usize]));
                written += 1;
            }
        }
        text
    }

    /// Read a key the user typed. Case, spaces and dashes do not matter, and
    /// the letters people confuse with digits (O, I, L) are accepted.
    pub fn parse(text: &str) -> Result<Self> {
        let mut bytes = Zeroizing::new(Vec::with_capacity(SECRET_LEN + CHECK_LEN));
        let (mut buffer, mut bits, mut count) = (0u32, 0u32, 0usize);
        for ch in text.chars() {
            let ch = match ch.to_ascii_uppercase() {
                ' ' | '-' | '\n' | '\t' | '\r' => continue,
                'O' => '0',
                'I' | 'L' => '1',
                other => other,
            };
            let value = ALPHABET
                .iter()
                .position(|&c| char::from(c) == ch)
                .ok_or(Error::RecoveryKeyInvalid)?;
            buffer = (buffer << 5) | value as u32;
            bits += 5;
            count += 1;
            if bits >= 8 {
                bits -= 8;
                bytes.push((buffer >> bits) as u8);
            }
        }
        if count != ENCODED_CHARS || bytes.len() != SECRET_LEN + CHECK_LEN {
            return Err(Error::RecoveryKeyInvalid);
        }
        let (secret, check) = bytes.split_at(SECRET_LEN);
        if Self::checksum(secret) != check {
            return Err(Error::RecoveryKeyInvalid);
        }
        let mut out = Zeroizing::new([0u8; SECRET_LEN]);
        out.copy_from_slice(secret);
        Ok(Self(out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_round_trips_and_is_forgiving_about_how_it_is_typed() {
        let key = RecoveryKey::generate();
        let text = key.to_text();
        assert_eq!(text.len(), 56 + 13);
        assert_eq!(text.split('-').count(), 14);
        assert!(text.split('-').all(|group| group.len() == 4));

        let again = RecoveryKey::parse(&text).unwrap();
        assert_eq!(again.0[..], key.0[..]);

        let sloppy = text
            .to_lowercase()
            .replace('-', "  ")
            .replace('0', "o")
            .replace('1', "l");
        assert_eq!(RecoveryKey::parse(&sloppy).unwrap().0[..], key.0[..]);
    }

    #[test]
    fn a_typo_is_caught_by_the_checksum() {
        let text = RecoveryKey::generate().to_text();
        let first = text.chars().next().unwrap();
        let swapped = if first == 'A' { 'B' } else { 'A' };
        let typo = format!("{swapped}{}", &text[1..]);
        assert!(matches!(
            RecoveryKey::parse(&typo),
            Err(Error::RecoveryKeyInvalid)
        ));
        assert!(matches!(
            RecoveryKey::parse("ABCD-EFGH"),
            Err(Error::RecoveryKeyInvalid)
        ));
        assert!(matches!(
            RecoveryKey::parse(&text.replace('-', "!")),
            Err(Error::RecoveryKeyInvalid)
        ));
        assert!(matches!(
            RecoveryKey::parse(""),
            Err(Error::RecoveryKeyInvalid)
        ));
    }

    #[test]
    fn two_keys_differ() {
        assert_ne!(RecoveryKey::generate().0[..], RecoveryKey::generate().0[..]);
    }
}

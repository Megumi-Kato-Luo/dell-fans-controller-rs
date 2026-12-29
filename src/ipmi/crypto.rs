//! Cryptographic primitives for IPMI 2.0 RMCP+ (cipher suites 3 and 17).

use aes::Aes128;
use cbc::cipher::{BlockDecryptMut, BlockEncryptMut, KeyIvInit, block_padding::NoPadding};
use hmac::{Hmac, Mac};
use rand::{RngCore, rngs::OsRng};
use sha1::Sha1;
use sha2::Sha256;

type HmacSha1 = Hmac<Sha1>;
type HmacSha256 = Hmac<Sha256>;
type Aes128CbcEnc = cbc::Encryptor<Aes128>;
type Aes128CbcDec = cbc::Decryptor<Aes128>;

/// Supported RMCP+ cipher suites.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CipherSuite {
    /// HMAC-SHA1 authentication, HMAC-SHA1-96 integrity, AES-CBC-128.
    #[default]
    Suite3,
    /// HMAC-SHA256 authentication, HMAC-SHA256-128 integrity, AES-CBC-128.
    Suite17,
}

impl CipherSuite {
    /// Parse a cipher suite number (3 or 17).
    #[must_use]
    pub fn from_u8(value: u8) -> Option<Self> {
        match value {
            3 => Some(Self::Suite3),
            17 => Some(Self::Suite17),
            _ => None,
        }
    }

    /// Numeric cipher suite id.
    #[must_use]
    pub const fn id(self) -> u8 {
        match self {
            Self::Suite3 => 3,
            Self::Suite17 => 17,
        }
    }

    /// RAKP authentication algorithm id.
    #[must_use]
    pub const fn auth_alg(self) -> u8 {
        match self {
            Self::Suite3 => 0x01,  // HMAC-SHA1
            Self::Suite17 => 0x03, // HMAC-SHA256
        }
    }

    /// Payload integrity algorithm id.
    #[must_use]
    pub const fn integrity_alg(self) -> u8 {
        match self {
            Self::Suite3 => 0x01,  // HMAC-SHA1-96
            Self::Suite17 => 0x03, // HMAC-SHA256-128
        }
    }

    /// Payload confidentiality algorithm id.
    #[must_use]
    pub const fn crypt_alg(self) -> u8 {
        0x01 // AES-CBC-128
    }

    /// Full HMAC digest length in bytes.
    #[must_use]
    pub const fn digest_len(self) -> usize {
        match self {
            Self::Suite3 => 20,
            Self::Suite17 => 32,
        }
    }

    /// Truncated authcode / integrity check value length in bytes.
    #[must_use]
    pub const fn authcode_len(self) -> usize {
        match self {
            Self::Suite3 => 12,
            Self::Suite17 => 16,
        }
    }
}

/// Compute HMAC-SHA1 or HMAC-SHA256 depending on the cipher suite.
///
/// # Panics
/// Panics only if the underlying HMAC implementation rejects the key length,
/// which cannot happen because HMAC accepts keys of any length.
#[must_use]
pub fn hmac_digest(suite: CipherSuite, key: &[u8], data: &[u8]) -> Vec<u8> {
    match suite {
        CipherSuite::Suite3 => {
            let mut mac = HmacSha1::new_from_slice(key).expect("HMAC accepts any key length");
            mac.update(data);
            mac.finalize().into_bytes().to_vec()
        }
        CipherSuite::Suite17 => {
            let mut mac = HmacSha256::new_from_slice(key).expect("HMAC accepts any key length");
            mac.update(data);
            mac.finalize().into_bytes().to_vec()
        }
    }
}

/// Constant-time comparison of two byte slices.
#[must_use]
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Encrypt an IPMI payload using AES-CBC-128 with the IPMI-specific padding
/// scheme. Returns `IV || ciphertext`.
///
/// # Panics
/// Panics if `key` is shorter than 16 bytes. Keys derived from RAKP are always
/// at least 20 bytes long.
#[must_use]
pub fn encrypt_payload(key: &[u8], plaintext: &[u8]) -> Vec<u8> {
    let key_bytes: [u8; 16] = key[..16].try_into().expect("K2 is at least 16 bytes");
    let mod_len = (plaintext.len() + 1) % 16;
    let pad_len = if mod_len == 0 { 0 } else { 16 - mod_len };

    let mut padded = Vec::with_capacity(plaintext.len() + pad_len + 1);
    padded.extend_from_slice(plaintext);
    for i in 0..pad_len {
        #[allow(clippy::cast_possible_truncation)]
        padded.push((i + 1) as u8);
    }
    #[allow(clippy::cast_possible_truncation)]
    padded.push(pad_len as u8);

    let mut iv = [0u8; 16];
    OsRng.fill_bytes(&mut iv);

    let ciphertext = Aes128CbcEnc::new((&key_bytes).into(), (&iv).into())
        .encrypt_padded_vec_mut::<NoPadding>(&padded);

    let mut out = Vec::with_capacity(16 + ciphertext.len());
    out.extend_from_slice(&iv);
    out.extend_from_slice(&ciphertext);
    out
}

/// Decrypt an IPMI payload of the form `IV || ciphertext` and remove the IPMI
/// padding. Returns an error if the length or padding is invalid.
///
/// # Errors
/// Returns a human-readable message if `data` has an invalid length, `key` is
/// shorter than 16 bytes, decryption fails, or the padding is malformed.
pub fn decrypt_payload(key: &[u8], data: &[u8]) -> std::result::Result<Vec<u8>, String> {
    if data.len() < 32 || (data.len() - 16) % 16 != 0 {
        return Err("encrypted payload has an invalid length".to_string());
    }
    let key_bytes: [u8; 16] = key[..16]
        .try_into()
        .map_err(|_| "encryption key is too short".to_string())?;
    let iv: [u8; 16] = data[..16]
        .try_into()
        .map_err(|_| "invalid IV".to_string())?;

    let plaintext = Aes128CbcDec::new((&key_bytes).into(), (&iv).into())
        .decrypt_padded_vec_mut::<NoPadding>(&data[16..])
        .map_err(|_| "failed to decrypt payload".to_string())?;

    let pad_len = usize::from(*plaintext.last().ok_or("empty plaintext")?);
    if pad_len + 1 > plaintext.len() {
        return Err("invalid padding length".to_string());
    }
    let payload_len = plaintext.len() - pad_len - 1;
    for i in 0..pad_len {
        #[allow(clippy::cast_possible_truncation)]
        let expected = (i + 1) as u8;
        if plaintext[payload_len + i] != expected {
            return Err("invalid padding bytes".to_string());
        }
    }
    Ok(plaintext[..payload_len].to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc2202_hmac_sha1_vector() {
        let digest = hmac_digest(CipherSuite::Suite3, &[0x0b; 20], b"Hi There");
        assert_eq!(
            digest,
            vec![
                0xb6, 0x17, 0x31, 0x86, 0x55, 0x05, 0x72, 0x64, 0xe2, 0x8b, 0xc0, 0xb6, 0xfb, 0x37,
                0x8c, 0x8e, 0xf1, 0x46, 0xbe, 0x00
            ]
        );
    }

    #[test]
    fn rfc4231_hmac_sha256_vector() {
        let digest = hmac_digest(CipherSuite::Suite17, &[0x0b; 20], b"Hi There");
        assert_eq!(
            digest,
            vec![
                0xb0, 0x34, 0x4c, 0x61, 0xd8, 0xdb, 0x38, 0x53, 0x5c, 0xa8, 0xaf, 0xce, 0xaf, 0x0b,
                0xf1, 0x2b, 0x88, 0x1d, 0xc2, 0x00, 0xc9, 0x83, 0x3d, 0xa7, 0x26, 0xe9, 0x37, 0x6c,
                0x2e, 0x32, 0xcf, 0xf7
            ]
        );
    }

    #[test]
    fn aes_payload_roundtrip_all_padding_cases() {
        let key = [0x42u8; 32];
        for len in 0..80 {
            let plaintext: Vec<u8> = (0..len)
                .map(|i| u8::try_from((i * 7 + 3) % 256).expect("fits in u8"))
                .collect();
            let encrypted = encrypt_payload(&key, &plaintext);
            assert_eq!(encrypted.len() % 16, 0);
            let decrypted = decrypt_payload(&key, &encrypted).expect("roundtrip");
            assert_eq!(decrypted, plaintext, "length {len}");
        }
    }

    #[test]
    fn aes_payload_rejects_tampering() {
        let key = [0x11u8; 32];
        let mut encrypted = encrypt_payload(&key, b"hello ipmi");
        encrypted[20] ^= 0x01;
        assert!(decrypt_payload(&key, &encrypted).is_err());
    }
}

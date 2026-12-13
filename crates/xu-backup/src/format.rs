//! `.xubk` container: magic + plaintext header (KDF/cipher params + manifest) +
//! zstd-compressed JSONL payload encrypted with XChaCha20-Poly1305.
//!
//! Header layout (little endian):
//!
//! ```text
//! "XUBK" (4 bytes) | format_version u16 | header_len u32 | header JSON | ciphertext
//! ```
//!
//! The header is authenticated as AEAD associated data, so tampering with KDF
//! parameters or the manifest makes decryption fail.

use std::fs;
use std::io::Write;
use std::path::Path;

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::error::{BackupError, Result};

pub const MAGIC: &[u8; 4] = b"XUBK";
pub const FORMAT_VERSION: u16 = 1;
pub const SALT_LEN: usize = 16;
pub const NONCE_LEN: usize = 24;
pub const KEY_LEN: usize = 32;
pub const MIN_PASSWORD_LEN: usize = 8;

/// Argon2id cost used for new backups. Stored in the header so old backups keep
/// restoring if these numbers change later.
pub const KDF_MEMORY_KIB: u32 = 64 * 1024;
pub const KDF_ITERATIONS: u32 = 3;
pub const KDF_PARALLELISM: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct KdfParams {
    pub algorithm: String,
    pub memory_kib: u32,
    pub iterations: u32,
    pub parallelism: u32,
    pub output_len: u32,
    pub salt_hex: String,
}

impl KdfParams {
    pub fn argon2id_defaults(salt: &[u8]) -> Self {
        Self {
            algorithm: "argon2id".into(),
            memory_kib: KDF_MEMORY_KIB,
            iterations: KDF_ITERATIONS,
            parallelism: KDF_PARALLELISM,
            output_len: KEY_LEN as u32,
            salt_hex: to_hex(salt),
        }
    }

    fn argon2(&self) -> Result<Argon2<'static>> {
        if self.algorithm != "argon2id" {
            return Err(BackupError::Other(format!(
                "unsupported kdf {:?}",
                self.algorithm
            )));
        }
        let params = Params::new(
            self.memory_kib,
            self.iterations,
            self.parallelism,
            Some(self.output_len as usize),
        )?;
        Ok(Argon2::new(Algorithm::Argon2id, Version::V0x13, params))
    }

    fn salt(&self) -> Result<Vec<u8>> {
        from_hex(&self.salt_hex).ok_or_else(|| BackupError::Corrupted("bad kdf salt".into()))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CipherParams {
    pub algorithm: String,
    pub nonce_hex: String,
}

impl CipherParams {
    pub fn xchacha_defaults(nonce: &[u8]) -> Self {
        Self {
            algorithm: "xchacha20poly1305".into(),
            nonce_hex: to_hex(nonce),
        }
    }

    fn nonce(&self) -> Result<Vec<u8>> {
        let nonce = from_hex(&self.nonce_hex)
            .ok_or_else(|| BackupError::Corrupted("bad cipher nonce".into()))?;
        if nonce.len() != NONCE_LEN {
            return Err(BackupError::Corrupted("bad cipher nonce length".into()));
        }
        Ok(nonce)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct TableSummary {
    pub name: String,
    pub rows: u64,
    /// SHA-256 over the payload lines of this table's rows.
    pub sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BackupManifest {
    pub app_version: String,
    pub schema_version: i64,
    pub created_at: String,
    pub device_id: String,
    pub tables: Vec<TableSummary>,
    /// Net worth per currency at backup time.
    pub totals_minor: Vec<(String, i64)>,
    pub transaction_count: i64,
    pub pending_count: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BackupHeader {
    pub format_version: u16,
    pub created_at: String,
    pub app_version: String,
    pub schema_version: i64,
    pub device_id: String,
    pub kdf: KdfParams,
    pub cipher: CipherParams,
    pub payload_len: u64,
    pub payload_sha256: String,
    pub manifest: BackupManifest,
}

pub fn derive_key(password: &str, kdf: &KdfParams) -> Result<Zeroizing<[u8; KEY_LEN]>> {
    let salt = kdf.salt()?;
    let mut key = Zeroizing::new([0u8; KEY_LEN]);
    kdf.argon2()?
        .hash_password_into(password.as_bytes(), salt.as_slice(), key.as_mut_slice())?;
    Ok(key)
}

/// Encrypts `plaintext` and writes a complete `.xubk` file atomically.
pub fn write_backup_file(
    out: &Path,
    password: &str,
    plaintext: &[u8],
    manifest: BackupManifest,
) -> Result<BackupHeader> {
    if password.chars().count() < MIN_PASSWORD_LEN {
        return Err(BackupError::WeakPassword(MIN_PASSWORD_LEN));
    }

    let salt = random_bytes::<SALT_LEN>()?;
    let nonce = random_bytes::<NONCE_LEN>()?;
    let kdf = KdfParams::argon2id_defaults(&salt);
    let cipher_params = CipherParams::xchacha_defaults(&nonce);
    let key = derive_key(password, &kdf)?;

    let mut header = BackupHeader {
        format_version: FORMAT_VERSION,
        created_at: manifest.created_at.clone(),
        app_version: manifest.app_version.clone(),
        schema_version: manifest.schema_version,
        device_id: manifest.device_id.clone(),
        kdf,
        cipher: cipher_params,
        payload_len: 0,
        payload_sha256: String::new(),
        manifest,
    };

    let aad = aad_bytes(&header)?;
    let cipher = XChaCha20Poly1305::new_from_slice(&key[..])
        .map_err(|_| BackupError::Other("invalid key length".into()))?;
    let nonce_bytes = header.cipher.nonce()?;
    let nonce_ref = XNonce::try_from(nonce_bytes.as_slice())
        .map_err(|_| BackupError::Corrupted("bad nonce".into()))?;
    let ciphertext = cipher
        .encrypt(
            &nonce_ref,
            chacha20poly1305::aead::Payload {
                msg: plaintext,
                aad: &aad,
            },
        )
        .map_err(|_| BackupError::Authentication)?;

    header.payload_len = ciphertext.len() as u64;
    header.payload_sha256 = sha256_hex(&ciphertext);

    // The header now changed (payload_len/sha), so the AAD used above is stale.
    // Keep the AAD free of those fields to avoid re-encrypting.
    let header_json = serde_json::to_vec(&header)?;
    let mut file = Vec::with_capacity(4 + 2 + 4 + header_json.len() + ciphertext.len());
    file.extend_from_slice(MAGIC);
    file.extend_from_slice(&FORMAT_VERSION.to_le_bytes());
    file.extend_from_slice(&(header_json.len() as u32).to_le_bytes());
    file.extend_from_slice(&header_json);
    file.extend_from_slice(&ciphertext);

    write_atomic(out, &file)?;
    Ok(header)
}

/// AAD deliberately excludes `payload_len`/`payload_sha256`/`manifest` sizes that
/// are only known after encryption.
fn aad_bytes(header: &BackupHeader) -> Result<Vec<u8>> {
    #[derive(Serialize)]
    struct Aad<'a> {
        magic: &'static str,
        format_version: u16,
        kdf: &'a KdfParams,
        cipher: &'a CipherParams,
        created_at: &'a str,
        device_id: &'a str,
        schema_version: i64,
        app_version: &'a str,
    }
    Ok(serde_json::to_vec(&Aad {
        magic: "XUBK",
        format_version: header.format_version,
        kdf: &header.kdf,
        cipher: &header.cipher,
        created_at: &header.created_at,
        device_id: &header.device_id,
        schema_version: header.schema_version,
        app_version: &header.app_version,
    })?)
}

/// Reads the file, checks the container, decrypts and decompresses the payload.
pub fn read_payload(path: &Path, password: &str) -> Result<(BackupHeader, String)> {
    let bytes = fs::read(path)?;
    let (header, ciphertext) = parse_container(&bytes)?;
    if (ciphertext.len() as u64) != header.payload_len {
        return Err(BackupError::Corrupted("payload length mismatch".into()));
    }
    if sha256_hex(&ciphertext) != header.payload_sha256 {
        return Err(BackupError::Corrupted("payload checksum mismatch".into()));
    }

    let key = derive_key(password, &header.kdf)?;
    let cipher = XChaCha20Poly1305::new_from_slice(&key[..])
        .map_err(|_| BackupError::Other("invalid key length".into()))?;
    let nonce_bytes = header.cipher.nonce()?;
    let nonce_ref = XNonce::try_from(nonce_bytes.as_slice())
        .map_err(|_| BackupError::Corrupted("bad nonce".into()))?;
    let aad = aad_bytes(&header)?;
    let compressed = cipher
        .decrypt(
            &nonce_ref,
            chacha20poly1305::aead::Payload {
                msg: &ciphertext,
                aad: &aad,
            },
        )
        .map_err(|_| BackupError::Authentication)?;

    let plaintext = zstd::decode_all(compressed.as_slice())
        .map_err(|e| BackupError::Corrupted(format!("zstd: {e}")))?;
    let text = String::from_utf8(plaintext)
        .map_err(|e| BackupError::Corrupted(format!("payload is not UTF-8: {e}")))?;
    Ok((header, text))
}

pub fn read_header(path: &Path) -> Result<BackupHeader> {
    let bytes = fs::read(path)?;
    let (header, _) = parse_container(&bytes)?;
    Ok(header)
}

fn parse_container(bytes: &[u8]) -> Result<(BackupHeader, &[u8])> {
    if bytes.len() < 10 || &bytes[..4] != MAGIC {
        return Err(BackupError::NotABackup);
    }
    let version = u16::from_le_bytes([bytes[4], bytes[5]]);
    let header_len = u32::from_le_bytes([bytes[6], bytes[7], bytes[8], bytes[9]]) as usize;
    let header_start: usize = 10;
    let header_end = header_start
        .checked_add(header_len)
        .ok_or_else(|| BackupError::Corrupted("header length overflow".into()))?;
    if header_end > bytes.len() {
        return Err(BackupError::Corrupted("truncated header".into()));
    }
    let header: BackupHeader = serde_json::from_slice(&bytes[header_start..header_end])?;
    if header.format_version != FORMAT_VERSION {
        return Err(BackupError::UnsupportedVersion(
            u32::from(header.format_version),
            u32::from(FORMAT_VERSION),
        ));
    }
    if version != header.format_version {
        return Err(BackupError::Corrupted(
            "container and header versions differ".into(),
        ));
    }
    Ok((header, &bytes[header_end..]))
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!(
        "{}.tmp",
        path.extension().and_then(|e| e.to_str()).unwrap_or("xubk")
    ));
    {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

fn random_bytes<const N: usize>() -> Result<[u8; N]> {
    let mut buf = [0u8; N];
    getrandom::fill(&mut buf).map_err(|e| BackupError::Other(format!("rng: {e}")))?;
    Ok(buf)
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    to_hex(&Sha256::digest(bytes))
}

pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn from_hex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}

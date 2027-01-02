use aes_gcm::{
    aead::{Aead, AeadCore, KeyInit, OsRng},
    Aes256Gcm, Nonce,
};
use anyhow::{Context, Result};
use base64::{engine::general_purpose, Engine as _};
use std::sync::OnceLock;

type Key = [u8; 32];

/// The key used before the keychain, and still when no key can be read. It is
/// public, so it only obfuscates. Written out because it used to be computed with
/// `DefaultHasher`, whose output Rust does not keep stable between releases.
const LEGACY_KEY: Key = [
    2, 89, 11, 216, 224, 84, 67, 189, 10, 81, 3, 208, 232, 92, 75, 181, 18, 73, 27, 200, 240, 68,
    83, 173, 26, 65, 19, 192, 248, 76, 91, 165,
];

/// Returns the stored key, creating it on first use. A keychain that cannot be read
/// is an error, never a reason to replace the key.
fn load_or_create_key(
    read: impl FnOnce() -> Result<Option<Vec<u8>>>,
    write: impl FnOnce(&[u8]) -> Result<()>,
) -> Result<Key> {
    if let Some(stored) = read()? {
        return stored
            .try_into()
            .map_err(|_| anyhow::anyhow!("The stored key has the wrong length"));
    }
    let key: Key = Aes256Gcm::generate_key(OsRng).into();
    write(&key)?;
    Ok(key)
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
fn read_keychain() -> Result<Key> {
    let entry = keyring::Entry::new("com.maxencerobinet.yupload", "token-key")?;
    load_or_create_key(
        || match entry.get_secret() {
            Ok(key) => Ok(Some(key)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.into()),
        },
        |key| Ok(entry.set_secret(key)?),
    )
}

/// Linux has no keychain a server can count on: the key is in a file only the user can read.
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn read_keychain() -> Result<Key> {
    let dir = KEY_DIR.get().cloned().or_else(crate::utils::file_ops::default_data_dir);
    read_key_file(&dir.context("No home folder")?.join("token-key"))
}

/// Set by a program given its data folder; elsewhere the desktop app's.
#[cfg_attr(any(target_os = "macos", target_os = "windows"), allow(dead_code))]
static KEY_DIR: OnceLock<std::path::PathBuf> = OnceLock::new();

/// Where the Linux key file is. Before the first token is read or written.
pub fn set_key_dir(dir: std::path::PathBuf) {
    let _ = KEY_DIR.set(dir);
}

/// Fails when tokens would be written with the public key: a server says so instead.
pub fn check_key() -> Result<()> {
    anyhow::ensure!(
        crate::config::fake_youtube_port().is_some() || keychain_key().is_some(),
        "The key that protects the tokens cannot be read: unlock the keychain, or check the token-key file in the data folder"
    );
    Ok(())
}

#[cfg(any(test, not(any(target_os = "macos", target_os = "windows"))))]
fn read_key_file(path: &std::path::Path) -> Result<Key> {
    let read = || match std::fs::read(path) {
        Ok(key) => Ok(Some(key)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(anyhow::Error::from(e)),
    };
    let created = load_or_create_key(read, |key| {
        // Written aside, then linked: the key appears whole or not at all, and one written
        // meanwhile stays.
        let aside = path.with_extension(uuid::Uuid::new_v4().to_string());
        crate::utils::file_ops::write_private(&aside, key, false)?;
        let linked = std::fs::hard_link(&aside, path);
        let _ = std::fs::remove_file(&aside);
        match linked {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => Err(e.into()),
            _ => Ok(()),
        }
    })?;
    // The one on disk, which another start may have written first.
    match read()? {
        Some(stored) => stored.try_into().map_err(|_| anyhow::anyhow!("The stored key has the wrong length")),
        None => Ok(created),
    }
}

/// Asked once per run: each access can prompt the user on macOS.
fn keychain_key() -> Option<Key> {
    static KEY: OnceLock<Option<Key>> = OnceLock::new();
    // Tests and runs against the fake YouTube never touch the real keychain.
    if cfg!(test) || crate::config::fake_youtube_port().is_some() {
        return None;
    }
    *KEY.get_or_init(|| {
        read_keychain()
            .map_err(|e| tracing::warn!("Keychain unavailable, using the built-in key: {}", e))
            .ok()
    })
}

/// Encrypt a token string before storing
///
/// Uses AES-256-GCM encryption with a random nonce.
/// Returns base64-encoded string containing nonce + ciphertext.
pub fn encrypt_token(token: &str) -> Result<String> {
    encrypt_with(&keychain_key().unwrap_or(LEGACY_KEY), token)
}

fn encrypt_with(key: &Key, token: &str) -> Result<String> {
    let cipher = Aes256Gcm::new_from_slice(key).context("Failed to create cipher")?;

    // Generate random nonce
    let nonce = Aes256Gcm::generate_nonce(&mut OsRng);

    // Encrypt
    let ciphertext = cipher
        .encrypt(&nonce, token.as_bytes())
        .map_err(|e| anyhow::anyhow!("Encryption failed: {}", e))?;

    // Combine nonce + ciphertext and encode as base64
    let mut combined = nonce.to_vec();
    combined.extend_from_slice(&ciphertext);
    let encoded = general_purpose::STANDARD.encode(&combined);

    Ok(encoded)
}

/// Decrypt a token string after retrieving from storage
///
/// Expects base64-encoded string containing nonce + ciphertext.
/// Returns the decrypted token string.
pub fn decrypt_token(encrypted: &str) -> Result<String> {
    keychain_key()
        .and_then(|key| decrypt_with(&key, encrypted).ok())
        .map_or_else(|| decrypt_with(&LEGACY_KEY, encrypted), Ok)
}

fn decrypt_with(key: &Key, encrypted: &str) -> Result<String> {
    let cipher = Aes256Gcm::new_from_slice(key).context("Failed to create cipher")?;

    // Decode from base64
    let combined = general_purpose::STANDARD
        .decode(encrypted)
        .context("Failed to decode base64")?;

    // Extract nonce (first 12 bytes for GCM)
    if combined.len() < 12 {
        anyhow::bail!("Encrypted data too short");
    }

    let nonce = Nonce::from_slice(&combined[..12]);
    let ciphertext = &combined[12..];

    // Decrypt
    let plaintext = cipher
        .decrypt(nonce, ciphertext)
        .map_err(|e| anyhow::anyhow!("Decryption failed: {}", e))?;

    String::from_utf8(plaintext).context("Decrypted data is not valid UTF-8")
}

/// What to store instead of `value` if it is still in an older format: under the
/// built-in key, or not encrypted at all. `None` when there is nothing to change.
pub fn upgrade_token(value: &serde_json::Value) -> Option<String> {
    upgrade_with(value, &keychain_key()?)
}

fn upgrade_with(value: &serde_json::Value, key: &Key) -> Option<String> {
    let json = match value.as_str() {
        Some(encrypted) => decrypt_with(&LEGACY_KEY, encrypted).ok()?,
        None => value.to_string(),
    };
    encrypt_with(key, &json).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_encrypt_decrypt() {
        let original = "test_token_12345";
        let encrypted = encrypt_token(original).unwrap();
        let decrypted = decrypt_token(&encrypted).unwrap();
        assert_eq!(original, decrypted);
    }

    /// `legacy-token` as the previous version of the app stored it.
    const STORED_BY_V0_2: &str = "79tXZ/cv4raBxMPR/vXCyErMMPK57AqVAmI+YS84MsJYSCE5Od2fvA==";

    #[test]
    fn reads_tokens_stored_by_the_previous_version() {
        assert_eq!(decrypt_token(STORED_BY_V0_2).unwrap(), "legacy-token");
    }

    #[test]
    fn upgrades_old_tokens_to_the_keychain_key_once() {
        let key = [7; 32];
        let upgraded = upgrade_with(&STORED_BY_V0_2.into(), &key).unwrap();

        assert_eq!(decrypt_with(&key, &upgraded).unwrap(), "legacy-token");
        assert!(decrypt_with(&LEGACY_KEY, &upgraded).is_err());
        assert_eq!(upgrade_with(&upgraded.into(), &key), None);

        // Older still: the token saved as plain JSON.
        let plain = serde_json::json!({ "access_token": "a" });
        let upgraded = upgrade_with(&plain, &key).unwrap();
        assert_eq!(decrypt_with(&key, &upgraded).unwrap(), plain.to_string());
    }

    #[test]
    fn creates_a_random_key_once_and_reuses_it() {
        let mut saved = None;
        let created = load_or_create_key(|| Ok(None), |key| {
            saved = Some(key.to_vec());
            Ok(())
        })
        .unwrap();

        assert_ne!(created, LEGACY_KEY);
        let reused = load_or_create_key(|| Ok(saved), |_| panic!("must not write")).unwrap();
        assert_eq!(reused, created);
    }

    #[test]
    fn an_unreadable_keychain_never_replaces_the_key() {
        let result = load_or_create_key(
            || anyhow::bail!("access denied"),
            |_| panic!("must not write"),
        );

        assert!(result.is_err());
    }

    #[test]
    fn a_key_file_is_created_once_and_only_its_owner_reads_it() {
        let dir = std::env::temp_dir().join(format!("yupload-key-{}", uuid::Uuid::new_v4()));
        let path = dir.join("token-key");
        let created = read_key_file(&path).unwrap();
        assert_eq!(read_key_file(&path).unwrap(), created);
        // Several first starts at once agree on one key, and leave nothing else behind.
        let other = dir.join("raced");
        let keys: Vec<Key> = std::thread::scope(|scope| {
            let starts: Vec<_> = (0..8).map(|_| scope.spawn(|| read_key_file(&other.join("token-key")).unwrap())).collect();
            starts.into_iter().map(|start| start.join().unwrap()).collect()
        });
        assert!(keys.iter().all(|key| key == &keys[0]));
        assert_eq!(std::fs::read_dir(&other).unwrap().count(), 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        std::fs::remove_dir_all(dir).ok();
    }

    /// Without the right features `keyring` silently keeps secrets in memory only.
    /// Run by hand: it writes to the real keychain, under a test name, and cleans up.
    #[test]
    #[ignore = "writes to the OS keychain"]
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    fn the_keychain_keeps_a_secret() {
        let entry = || keyring::Entry::new("com.maxencerobinet.yupload.test", "token-key").unwrap();
        entry().set_secret(&[1, 2, 3]).unwrap();
        let read = entry().get_secret();
        entry().delete_credential().unwrap();
        assert_eq!(read.unwrap(), [1, 2, 3]);
    }
}

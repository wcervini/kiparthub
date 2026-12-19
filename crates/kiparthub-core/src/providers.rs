//! Configuración de proveedores de componentes almacenada en SQLite.
//! La contraseña y la API key se guardan cifradas (AES-256-GCM) en la base de
//! datos; la clave maestra vive en el gestor de credenciales del sistema o,
//! como respaldo, en un archivo 0600 fuera de los proyectos.

use std::env;
use std::fs;
use std::path::PathBuf;

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use serde::{Deserialize, Serialize};

use crate::config::{config_dir, keyring_get_for, keyring_set_for};
use crate::error::{KiparThubError, Result};

const KEYRING_PROVIDER_KEY: &str = "providers_encryption_key";
const ENC_PREFIX: &str = "enc:v1:";

/// Proveedor electrónico configurado por el usuario (secretos descifrados en memoria).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderConfig {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub url: String,
    pub username: String,
    pub email: String,
    pub password: String,
    pub api_key: String,
    pub enabled: bool,
    pub supports_datasheet: bool,
    pub supports_footprint: bool,
    pub supports_3d: bool,
    pub supports_pinout: bool,
}

impl Default for ProviderConfig {
    fn default() -> Self {
        Self {
            id: 0,
            name: String::new(),
            kind: "mouser".to_string(),
            url: String::new(),
            username: String::new(),
            email: String::new(),
            password: String::new(),
            api_key: String::new(),
            enabled: true,
            supports_datasheet: true,
            supports_footprint: false,
            supports_3d: false,
            supports_pinout: false,
        }
    }
}

/// Vista pública para la interfaz: nunca devuelve contraseña ni API key.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProviderView {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub url: String,
    pub username: String,
    pub email: String,
    pub has_password: bool,
    pub has_api_key: bool,
    pub enabled: bool,
    pub supports_datasheet: bool,
    pub supports_footprint: bool,
    pub supports_3d: bool,
    pub supports_pinout: bool,
}

impl ProviderConfig {
    pub fn to_view(&self) -> ProviderView {
        ProviderView {
            id: self.id,
            name: self.name.clone(),
            kind: self.kind.clone(),
            url: self.url.clone(),
            username: self.username.clone(),
            email: self.email.clone(),
            has_password: !self.password.is_empty(),
            has_api_key: !self.api_key.is_empty(),
            enabled: self.enabled,
            supports_datasheet: self.supports_datasheet,
            supports_footprint: self.supports_footprint,
            supports_3d: self.supports_3d,
            supports_pinout: self.supports_pinout,
        }
    }
}

/// Datos del formulario de proveedor. En edición, `password`/`api_key` vacíos
/// conservan el secreto existente; al crear se guardan si no están vacíos.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProviderInput {
    pub id: Option<i64>,
    pub name: String,
    pub kind: String,
    pub url: String,
    pub username: String,
    pub email: String,
    pub password: String,
    pub api_key: String,
    pub enabled: bool,
    pub supports_datasheet: bool,
    pub supports_footprint: bool,
    pub supports_3d: bool,
    pub supports_pinout: bool,
}

fn base64_engine() -> &'static base64::engine::general_purpose::GeneralPurpose {
    &base64::engine::general_purpose::STANDARD
}

fn decode_key(text: &str) -> Result<[u8; 32]> {
    let bytes = base64_engine().decode(text.trim()).map_err(|e| {
        KiparThubError::Config(format!("Clave de cifrado de proveedores inválida: {e}"))
    })?;
    if bytes.len() != 32 {
        return Err(KiparThubError::Config(
            "La clave de cifrado de proveedores debe tener 32 bytes.".to_string(),
        ));
    }
    let mut key = [0u8; 32];
    key.copy_from_slice(&bytes);
    Ok(key)
}

fn random_bytes(buf: &mut [u8]) -> Result<()> {
    getrandom::getrandom(buf)
        .map_err(|e| KiparThubError::Config(format!("No se pudo generar aleatoriedad: {e}")))
}

fn provider_key_path() -> PathBuf {
    config_dir().join("providers.key")
}

fn write_provider_key_file(path: &std::path::Path, encoded: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("key.tmp");
    fs::write(&tmp, format!("{encoded}\n"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600))?;
    }
    fs::rename(tmp, path)?;
    Ok(())
}

fn load_or_create_master_key() -> Result<[u8; 32]> {
    for name in ["KIPARTHUB_PROVIDER_KEY", "TECNOKEY_PROVIDER_KEY"] {
        if let Ok(value) = env::var(name) {
            if !value.trim().is_empty() {
                return decode_key(&value);
            }
        }
    }
    let key_path = provider_key_path();
    if let Some(stored) = keyring_get_for(KEYRING_PROVIDER_KEY) {
        if let Ok(key) = decode_key(&stored) {
            // Mantener también el archivo 0600 como respaldo por si el gestor de
            // credenciales no está disponible en un arranque posterior.
            let _ = write_provider_key_file(&key_path, stored.trim());
            return Ok(key);
        }
    }
    if let Ok(text) = fs::read_to_string(&key_path) {
        if let Ok(key) = decode_key(&text) {
            return Ok(key);
        }
    }
    let mut key = [0u8; 32];
    random_bytes(&mut key)?;
    let encoded = base64_engine().encode(key);
    // Guardar siempre en archivo 0600 además del gestor de credenciales: si el
    // keyring falla o no está desbloqueado, los secretos siguen siendo legibles.
    let file_saved = write_provider_key_file(&key_path, &encoded).is_ok();
    let keyring_saved = keyring_set_for(KEYRING_PROVIDER_KEY, &encoded).is_ok();
    if !file_saved && !keyring_saved {
        return Err(KiparThubError::Config(format!(
            "No se pudo guardar la clave maestra de proveedores en {} ni en el gestor de credenciales.",
            key_path.display()
        )));
    }
    Ok(key)
}

/// Cifra un secreto para almacenarlo en SQLite. Cadena vacía permanece vacía.
pub fn encrypt_secret(plain: &str) -> Result<String> {
    if plain.is_empty() {
        return Ok(String::new());
    }
    let key = load_or_create_master_key()?;
    let cipher = Aes256Gcm::new_from_slice(&key)
        .map_err(|e| KiparThubError::Config(format!("No se pudo iniciar el cifrado: {e}")))?;
    let mut nonce_bytes = [0u8; 12];
    random_bytes(&mut nonce_bytes)?;
    let ciphertext = cipher
        .encrypt(Nonce::from_slice(&nonce_bytes), plain.as_bytes())
        .map_err(|e| KiparThubError::Config(format!("No se pudo cifrar el secreto: {e}")))?;
    let mut combined = nonce_bytes.to_vec();
    combined.extend_from_slice(&ciphertext);
    Ok(format!("{ENC_PREFIX}{}", base64_engine().encode(combined)))
}

/// Descifra un secreto almacenado en SQLite. Admite valores antiguos sin cifrar.
pub fn decrypt_secret(stored: &str) -> Result<String> {
    if stored.is_empty() {
        return Ok(String::new());
    }
    if !stored.starts_with(ENC_PREFIX) {
        return Ok(stored.to_string());
    }
    let key = load_or_create_master_key()?;
    let cipher = Aes256Gcm::new_from_slice(&key)
        .map_err(|e| KiparThubError::Config(format!("No se pudo iniciar el descifrado: {e}")))?;
    let payload = base64_engine()
        .decode(stored.trim_start_matches(ENC_PREFIX))
        .map_err(|e| KiparThubError::Config(format!("Secreto de proveedor corrupto: {e}")))?;
    if payload.len() <= 12 {
        return Err(KiparThubError::Config(
            "Secreto de proveedor corrupto.".to_string(),
        ));
    }
    let nonce = Nonce::from_slice(&payload[..12]);
    let plaintext = cipher.decrypt(nonce, &payload[12..]).map_err(|e| {
        KiparThubError::Config(format!(
            "No se pudo descifrar el secreto del proveedor: {e}"
        ))
    })?;
    String::from_utf8(plaintext)
        .map_err(|e| KiparThubError::Config(format!("Secreto de proveedor inválido: {e}")))
}

#[cfg(test)]
pub(crate) fn use_test_master_key() {
    use std::sync::Once;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let key = base64_engine().encode([7u8; 32]);
        env::set_var("KIPARTHUB_PROVIDER_KEY", key);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encrypt_decrypt_roundtrip_and_no_plaintext_in_stored() {
        use_test_master_key();
        let plain = "contraseña-super-secreta-CSE";
        let stored = encrypt_secret(plain).unwrap();
        assert!(stored.starts_with(ENC_PREFIX));
        assert!(!stored.contains(plain));
        assert_eq!(decrypt_secret(&stored).unwrap(), plain);
        assert_eq!(decrypt_secret("").unwrap(), "");
        assert_eq!(decrypt_secret("plain-old").unwrap(), "plain-old");
    }
}

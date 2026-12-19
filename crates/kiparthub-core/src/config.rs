use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::catalog::Catalog;
use crate::error::{KiparThubError, Result};

pub const CREDENTIAL_MOUSER_API_KEY: &str = "mouser_api_key";
pub const CREDENTIAL_CSE_EMAIL: &str = "cse_email";
pub const CREDENTIAL_CSE_PASSWORD: &str = "cse_password";
const SEEDED_MOUSER_PROVIDER: &str = "Mouser";
const SEEDED_CSE_PROVIDER: &str = "Component Search Engine";

pub const API_KEY_ENV_VARS: [&str; 4] = [
    "KIPARTHUB_MOUSER_API_KEY",
    "TECNOKEY_MOUSER_API_KEY",
    "MOUSER_API_KEY",
    "MOUSER_APY_KEY",
];
const KEYRING_SERVICE: &str = "kiparthub-desktop";
const LEGACY_KEYRING_SERVICE: &str = "tecnokey-desktop";
const KEYRING_USER: &str = "mouser_api_key";
const KEYRING_CSE_EMAIL: &str = "cse_email";
const KEYRING_CSE_PASSWORD: &str = "cse_password";
pub const CSE_EMAIL_ENV_VARS: [&str; 3] =
    ["KIPARTHUB_CSE_EMAIL", "TECNOKEY_CSE_EMAIL", "CSE_EMAIL"];
pub const CSE_PASSWORD_ENV_VARS: [&str; 3] = [
    "KIPARTHUB_CSE_PASSWORD",
    "TECNOKEY_CSE_PASSWORD",
    "CSE_PASSWORD",
];
const APP_DIR_NAME: &str = "kiparthub";
const LEGACY_DIR_NAME: &str = "tecnokey";
const DATABASE_NAME: &str = "kiparthub.db";
const LEGACY_DATABASE_NAME: &str = "tecnokey.db";

/// Origen de la clave de API configurada (nunca se guarda en logs ni proyectos).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeySource {
    Env,
    Database,
    Keyring,
    File,
    None,
}

impl KeySource {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Env => "variable de entorno",
            Self::Database => "base de datos SQLite global (cifrada)",
            Self::Keyring => "gestor de credenciales del sistema",
            Self::File => "archivo de configuración (0600)",
            Self::None => "no configurada",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Config {
    pub mouser_api_key: String,
    pub key_source: KeySource,
    /// Cuenta de Component Search Engine (nunca se registra en logs).
    pub cse_email: String,
    pub cse_password: String,
    pub cse_credential_source: KeySource,
    pub cache_enabled: bool,
    pub cache_ttl_seconds: u64,
    pub request_timeout_seconds: u64,
    pub max_download_mb: usize,
    pub config_path: PathBuf,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            mouser_api_key: String::new(),
            key_source: KeySource::None,
            cse_email: String::new(),
            cse_password: String::new(),
            cse_credential_source: KeySource::None,
            cache_enabled: true,
            cache_ttl_seconds: 600,
            request_timeout_seconds: 20,
            max_download_mb: 80,
            config_path: config_dir().join("config.json"),
        }
    }
}

fn home_dir() -> PathBuf {
    env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn env_override(names: &[&str]) -> Option<PathBuf> {
    for name in names {
        if let Some(value) = env::var_os(name) {
            if !value.is_empty() {
                return Some(PathBuf::from(value));
            }
        }
    }
    None
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> std::io::Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let target = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_recursive(&entry.path(), &target)?;
        } else if entry.file_type()?.is_file() && !target.exists() {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

/// Migra una sola vez un directorio heredado `tecnokey` al nuevo `kiparthub`.
fn migrate_legacy_dir(legacy: &Path, current: &Path, rename_database: bool) {
    if current.exists() || !legacy.exists() {
        return;
    }
    if copy_dir_recursive(legacy, current).is_err() {
        return;
    }
    if rename_database {
        let old_db = current.join(LEGACY_DATABASE_NAME);
        let new_db = current.join(DATABASE_NAME);
        if old_db.is_file() && !new_db.exists() {
            let _ = fs::rename(&old_db, &new_db);
        }
    }
}

fn config_paths() -> (PathBuf, PathBuf) {
    let base = if cfg!(target_os = "windows") {
        env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join("AppData").join("Roaming"))
    } else if cfg!(target_os = "macos") {
        home_dir().join("Library").join("Application Support")
    } else {
        env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join(".config"))
    };
    (base.join(APP_DIR_NAME), base.join(LEGACY_DIR_NAME))
}

fn cache_paths() -> (PathBuf, PathBuf) {
    if cfg!(target_os = "windows") {
        let base = env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join("AppData").join("Local"));
        (
            base.join(APP_DIR_NAME).join("cache"),
            base.join(LEGACY_DIR_NAME).join("cache"),
        )
    } else if cfg!(target_os = "macos") {
        let base = home_dir().join("Library").join("Caches");
        (base.join(APP_DIR_NAME), base.join(LEGACY_DIR_NAME))
    } else {
        let base = env::var_os("XDG_CACHE_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join(".cache"));
        (base.join(APP_DIR_NAME), base.join(LEGACY_DIR_NAME))
    }
}

fn data_paths() -> (PathBuf, PathBuf) {
    let base = if cfg!(target_os = "windows") {
        env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join("AppData").join("Local"))
    } else if cfg!(target_os = "macos") {
        home_dir().join("Library").join("Application Support")
    } else {
        env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home_dir().join(".local").join("share"))
    };
    (base.join(APP_DIR_NAME), base.join(LEGACY_DIR_NAME))
}

pub fn config_dir() -> PathBuf {
    if let Some(dir) = env_override(&["KIPARTHUB_CONFIG_DIR", "TECNOKEY_CONFIG_DIR"]) {
        return dir;
    }
    let (current, legacy) = config_paths();
    migrate_legacy_dir(&legacy, &current, false);
    current
}

pub fn cache_dir() -> PathBuf {
    if let Some(dir) = env_override(&["KIPARTHUB_CACHE_DIR", "TECNOKEY_CACHE_DIR"]) {
        return dir;
    }
    let (current, legacy) = cache_paths();
    migrate_legacy_dir(&legacy, &current, false);
    current
}

/// Directorio de datos de usuario (SQLite, descargas vigiladas, etc.).
pub fn data_dir() -> PathBuf {
    if let Some(dir) = env_override(&["KIPARTHUB_DATA_DIR", "TECNOKEY_DATA_DIR"]) {
        return dir;
    }
    let (current, legacy) = data_paths();
    migrate_legacy_dir(&legacy, &current, true);
    current
}

pub fn catalog_path() -> PathBuf {
    data_dir().join(DATABASE_NAME)
}

fn open_global_catalog_for_read() -> Option<Catalog> {
    let path = catalog_path();
    if !path.exists() {
        return None;
    }
    Catalog::open(&path).ok()
}

fn open_global_catalog() -> Result<Catalog> {
    Catalog::open(&catalog_path()).map_err(|e| {
        KiparThubError::Config(format!(
            "No se pudo abrir la base de datos global SQLite {}: {e}",
            catalog_path().display()
        ))
    })
}

fn keyring_entry_for(service: &str, user: &str) -> Result<keyring::Entry> {
    keyring::Entry::new(service, user).map_err(|e| {
        KiparThubError::Config(format!("No se pudo abrir el gestor de credenciales: {e}"))
    })
}

fn keyring_entry(user: &str) -> Result<keyring::Entry> {
    keyring_entry_for(KEYRING_SERVICE, user)
}

fn keyring_disabled() -> bool {
    for name in ["KIPARTHUB_DISABLE_KEYRING", "TECNOKEY_DISABLE_KEYRING"] {
        if matches!(
            env::var(name).ok().as_deref().map(str::trim),
            Some("1") | Some("true") | Some("TRUE") | Some("yes") | Some("YES")
        ) {
            return true;
        }
    }
    false
}

pub(crate) fn keyring_get_for(user: &str) -> Option<String> {
    if keyring_disabled() {
        return None;
    }
    for service in [KEYRING_SERVICE, LEGACY_KEYRING_SERVICE] {
        if let Ok(entry) = keyring_entry_for(service, user) {
            if let Ok(value) = entry.get_password() {
                if !value.trim().is_empty() {
                    return Some(value);
                }
            }
        }
    }
    None
}

pub(crate) fn keyring_set_for(user: &str, value: &str) -> Result<()> {
    if keyring_disabled() {
        return Err(KiparThubError::Config(
            "Gestor de credenciales deshabilitado (KIPARTHUB_DISABLE_KEYRING).".to_string(),
        ));
    }
    let entry = keyring_entry(user)?;
    entry.set_password(value).map_err(|e| {
        KiparThubError::Config(format!(
            "No se pudo guardar la credencial en el gestor de credenciales: {e}"
        ))
    })
}

fn keyring_delete_for(user: &str) {
    if keyring_disabled() {
        return;
    }
    for service in [KEYRING_SERVICE, LEGACY_KEYRING_SERVICE] {
        if let Ok(entry) = keyring_entry_for(service, user) {
            let _ = entry.delete_credential();
        }
    }
}

fn keyring_get() -> Option<String> {
    keyring_get_for(KEYRING_USER)
}

fn keyring_delete() {
    keyring_delete_for(KEYRING_USER);
}

fn read_config_object(path: &Path) -> Result<Map<String, Value>> {
    if !path.exists() {
        return Ok(Map::new());
    }
    let text = fs::read_to_string(path)
        .map_err(|e| KiparThubError::Config(format!("No se pudo leer {}: {e}", path.display())))?;
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    let value: Value = serde_json::from_str(&text).map_err(|e| {
        KiparThubError::Config(format!(
            "El archivo de configuración {} no contiene JSON válido: {e}",
            path.display()
        ))
    })?;
    value.as_object().cloned().ok_or_else(|| {
        KiparThubError::Config(
            "El archivo de configuración de KiparThub no es un objeto JSON.".to_string(),
        )
    })
}

fn write_config_object(path: &Path, data: &Map<String, Value>) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    let text = format!(
        "{}\n",
        serde_json::to_string_pretty(&Value::Object(data.clone())).map_err(|e| {
            KiparThubError::Config(format!("No se pudo serializar la configuración: {e}"))
        })?
    );
    fs::write(&tmp, text)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    fs::rename(&tmp, path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

impl Config {
    pub fn load() -> Result<Self> {
        let path = config_dir().join("config.json");
        let data = read_config_object(&path)?;
        let mut cfg = Self {
            config_path: path,
            mouser_api_key: String::new(),
            key_source: KeySource::None,
            cse_email: String::new(),
            cse_password: String::new(),
            cse_credential_source: KeySource::None,
            cache_enabled: data
                .get("cache_enabled")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            cache_ttl_seconds: data
                .get("cache_ttl_seconds")
                .and_then(Value::as_u64)
                .unwrap_or(600),
            request_timeout_seconds: data
                .get("request_timeout_seconds")
                .and_then(Value::as_u64)
                .unwrap_or(20)
                .max(1),
            max_download_mb: data
                .get("max_download_mb")
                .and_then(Value::as_u64)
                .unwrap_or(80) as usize,
        };

        // Mouser: entorno > base de datos global (cifrada) > keyring/archivo heredados.
        for name in API_KEY_ENV_VARS {
            if let Ok(value) = env::var(name) {
                let trimmed = value.trim();
                if !trimmed.is_empty() {
                    cfg.mouser_api_key = trimmed.to_string();
                    cfg.key_source = KeySource::Env;
                    break;
                }
            }
        }
        if cfg.mouser_api_key.is_empty() {
            if let Some(catalog) = open_global_catalog_for_read() {
                if let Ok(Some(value)) = catalog.get_credential(CREDENTIAL_MOUSER_API_KEY) {
                    let trimmed = value.trim();
                    if !trimmed.is_empty() {
                        cfg.mouser_api_key = trimmed.to_string();
                        cfg.key_source = KeySource::Database;
                    }
                }
            }
        }
        if cfg.mouser_api_key.is_empty() {
            if let Some(value) = keyring_get() {
                cfg.mouser_api_key = value;
                cfg.key_source = KeySource::Keyring;
            }
        }
        if cfg.mouser_api_key.is_empty() {
            if let Some(value) = data.get("mouser_api_key").and_then(Value::as_str) {
                let trimmed = value.trim();
                if !trimmed.is_empty() {
                    cfg.mouser_api_key = trimmed.to_string();
                    cfg.key_source = KeySource::File;
                }
            }
        }

        // Component Search Engine: entorno > base de datos global > keyring/archivo heredados.
        let env_email = CSE_EMAIL_ENV_VARS
            .iter()
            .find_map(|name| env::var(name).ok().filter(|v| !v.trim().is_empty()));
        let env_password = CSE_PASSWORD_ENV_VARS
            .iter()
            .find_map(|name| env::var(name).ok().filter(|v| !v.trim().is_empty()));
        if let (Some(email), Some(password)) = (env_email, env_password) {
            cfg.cse_email = email.trim().to_string();
            cfg.cse_password = password;
            cfg.cse_credential_source = KeySource::Env;
        } else {
            if let Some(catalog) = open_global_catalog_for_read() {
                if let (Ok(Some(email)), Ok(Some(password))) = (
                    catalog.get_credential(CREDENTIAL_CSE_EMAIL),
                    catalog.get_credential(CREDENTIAL_CSE_PASSWORD),
                ) {
                    if !email.trim().is_empty() && !password.is_empty() {
                        cfg.cse_email = email.trim().to_string();
                        cfg.cse_password = password;
                        cfg.cse_credential_source = KeySource::Database;
                    }
                }
            }
            if cfg.cse_credential_source == KeySource::None {
                if let (Some(email), Some(password)) = (
                    keyring_get_for(KEYRING_CSE_EMAIL),
                    keyring_get_for(KEYRING_CSE_PASSWORD),
                ) {
                    cfg.cse_email = email;
                    cfg.cse_password = password;
                    cfg.cse_credential_source = KeySource::Keyring;
                } else {
                    let email = data
                        .get("cse_email")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim()
                        .to_string();
                    let password = data
                        .get("cse_password")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    if !email.is_empty() && !password.is_empty() {
                        cfg.cse_email = email;
                        cfg.cse_password = password;
                        cfg.cse_credential_source = KeySource::File;
                    }
                }
            }
        }
        Ok(cfg)
    }

    pub fn has_cse_credentials(&self) -> bool {
        !self.cse_email.trim().is_empty() && !self.cse_password.is_empty()
    }

    pub fn require_cse_credentials(&self) -> Result<(String, String)> {
        if !self.has_cse_credentials() {
            return Err(KiparThubError::CredentialsMissing(
                "Falta la cuenta de Component Search Engine. Configúrala en Configuración \
                 (se guarda cifrada en la base de datos SQLite global)."
                    .to_string(),
            ));
        }
        Ok((self.cse_email.clone(), self.cse_password.clone()))
    }

    fn cleanup_legacy_mouser(&self) {
        if let Ok(mut data) = read_config_object(&self.config_path) {
            if data.remove("mouser_api_key").is_some() {
                let _ = write_config_object(&self.config_path, &data);
            }
        }
        keyring_delete();
    }

    fn cleanup_legacy_cse(&self) {
        if let Ok(mut data) = read_config_object(&self.config_path) {
            let removed_email = data.remove("cse_email").is_some();
            let removed_password = data.remove("cse_password").is_some();
            if removed_email || removed_password {
                let _ = write_config_object(&self.config_path, &data);
            }
        }
        keyring_delete_for(KEYRING_CSE_EMAIL);
        keyring_delete_for(KEYRING_CSE_PASSWORD);
    }

    /// Guarda la cuenta de CSE cifrada en la base de datos SQLite global.
    pub fn save_cse_credentials(&mut self, email: &str, password: &str) -> Result<KeySource> {
        let email = email.trim();
        let password = password.trim_end_matches(['\r', '\n']);
        if email.is_empty() || password.is_empty() {
            return Err(KiparThubError::Config(
                "El email y la contraseña de Component Search Engine no pueden estar vacíos."
                    .to_string(),
            ));
        }
        let catalog = open_global_catalog()?;
        catalog.set_credentials(&[
            (CREDENTIAL_CSE_EMAIL, email),
            (CREDENTIAL_CSE_PASSWORD, password),
        ])?;
        let _ = catalog.update_provider_credentials_by_name(
            SEEDED_CSE_PROVIDER,
            Some(email),
            Some(password),
            None,
        );
        self.cleanup_legacy_cse();
        self.cse_email = email.to_string();
        self.cse_password = password.to_string();
        self.cse_credential_source = KeySource::Database;
        Ok(KeySource::Database)
    }

    pub fn clear_cse_credentials(&mut self) -> Result<()> {
        let catalog = open_global_catalog()?;
        catalog.delete_credentials(&[CREDENTIAL_CSE_EMAIL, CREDENTIAL_CSE_PASSWORD])?;
        let _ = catalog.update_provider_credentials_by_name(
            SEEDED_CSE_PROVIDER,
            Some(""),
            Some(""),
            None,
        );
        self.cleanup_legacy_cse();
        self.cse_email.clear();
        self.cse_password.clear();
        self.cse_credential_source = KeySource::None;
        Ok(())
    }

    pub fn require_mouser_key(&self) -> Result<String> {
        if self.mouser_api_key.trim().is_empty() {
            return Err(KiparThubError::CredentialsMissing(
                "Falta la clave de la API de Mouser. Define la variable de entorno MOUSER_API_KEY \
                 (o KIPARTHUB_MOUSER_API_KEY) o guárdala desde Configuración. \
                 Puedes solicitar una clave en https://www.mouser.com/api-search/."
                    .to_string(),
            ));
        }
        Ok(self.mouser_api_key.clone())
    }

    /// Guarda la clave cifrada en la base de datos SQLite global.
    pub fn save_api_key(&mut self, api_key: &str) -> Result<KeySource> {
        let key = api_key.trim();
        let catalog = open_global_catalog()?;
        if key.is_empty() {
            catalog.delete_credentials(&[CREDENTIAL_MOUSER_API_KEY])?;
            let _ = catalog.update_provider_credentials_by_name(
                SEEDED_MOUSER_PROVIDER,
                None,
                None,
                Some(""),
            );
            self.cleanup_legacy_mouser();
            self.mouser_api_key.clear();
            self.key_source = KeySource::None;
            return Ok(KeySource::None);
        }
        catalog.set_credentials(&[(CREDENTIAL_MOUSER_API_KEY, key)])?;
        let _ = catalog.update_provider_credentials_by_name(
            SEEDED_MOUSER_PROVIDER,
            None,
            None,
            Some(key),
        );
        self.cleanup_legacy_mouser();
        self.mouser_api_key = key.to_string();
        self.key_source = KeySource::Database;
        Ok(KeySource::Database)
    }

    /// Migra a la base de datos global las credenciales heredadas encontradas en
    /// keyring o `config.json`. No hace nada con variables de entorno ni con
    /// credenciales que ya estén en SQLite.
    pub fn migrate_legacy_credentials(&mut self) -> Result<()> {
        let mouser_needed = matches!(self.key_source, KeySource::Keyring | KeySource::File)
            && !self.mouser_api_key.trim().is_empty();
        let cse_needed = matches!(
            self.cse_credential_source,
            KeySource::Keyring | KeySource::File
        ) && self.has_cse_credentials();
        if !mouser_needed && !cse_needed {
            return Ok(());
        }
        let catalog = open_global_catalog()?;
        if mouser_needed {
            catalog.set_credentials(&[(CREDENTIAL_MOUSER_API_KEY, &self.mouser_api_key)])?;
            let _ = catalog.update_provider_credentials_by_name(
                SEEDED_MOUSER_PROVIDER,
                None,
                None,
                Some(&self.mouser_api_key),
            );
            self.key_source = KeySource::Database;
            self.cleanup_legacy_mouser();
        }
        if cse_needed {
            catalog.set_credentials(&[
                (CREDENTIAL_CSE_EMAIL, &self.cse_email),
                (CREDENTIAL_CSE_PASSWORD, &self.cse_password),
            ])?;
            let _ = catalog.update_provider_credentials_by_name(
                SEEDED_CSE_PROVIDER,
                Some(&self.cse_email),
                Some(&self.cse_password),
                None,
            );
            self.cse_credential_source = KeySource::Database;
            self.cleanup_legacy_cse();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_loads_file_values_without_keyring() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        fs::write(
            &path,
            r#"{"mouser_api_key":"abc","cache_ttl_seconds":12,"max_download_mb":5}"#,
        )
        .unwrap();
        let data = read_config_object(&path).unwrap();
        assert_eq!(data["mouser_api_key"], "abc");
        assert_eq!(data["cache_ttl_seconds"], 12);
    }

    fn isolate_global_paths(tmp: &tempfile::TempDir) {
        env::set_var("KIPARTHUB_CONFIG_DIR", tmp.path().join("config"));
        env::set_var("KIPARTHUB_DATA_DIR", tmp.path().join("data"));
        env::set_var("KIPARTHUB_DISABLE_KEYRING", "1");
        for name in API_KEY_ENV_VARS {
            env::remove_var(name);
        }
        for name in CSE_EMAIL_ENV_VARS.into_iter().chain(CSE_PASSWORD_ENV_VARS) {
            env::remove_var(name);
        }
        crate::providers::use_test_master_key();
    }

    #[test]
    fn global_credentials_roundtrip_sqlite_encrypted_and_legacy_migration() {
        let tmp = tempfile::tempdir().unwrap();
        isolate_global_paths(&tmp);
        let config_path = config_dir().join("config.json");
        fs::create_dir_all(config_dir()).unwrap();
        fs::write(
            &config_path,
            r#"{"cache_enabled":false,"mouser_api_key":"legacy-mouser","cse_email":"legacy@example.com","cse_password":"legacy-cse"}"#,
        )
        .unwrap();
        let mut cfg = Config {
            config_path: config_path.clone(),
            mouser_api_key: "legacy-mouser".to_string(),
            key_source: KeySource::File,
            cse_email: "legacy@example.com".to_string(),
            cse_password: "legacy-cse".to_string(),
            cse_credential_source: KeySource::File,
            cache_enabled: false,
            ..Config::default()
        };
        cfg.migrate_legacy_credentials().unwrap();
        assert_eq!(cfg.key_source, KeySource::Database);
        assert_eq!(cfg.cse_credential_source, KeySource::Database);

        // config.json conserva solo opciones no secretas y sin permisos abiertos.
        let legacy = read_config_object(&config_path).unwrap();
        assert_eq!(legacy["cache_enabled"], false);
        assert!(!legacy.contains_key("mouser_api_key"));
        assert!(!legacy.contains_key("cse_email"));
        assert!(!legacy.contains_key("cse_password"));

        let catalog = Catalog::open(&catalog_path()).unwrap();
        assert_eq!(
            catalog
                .get_credential(CREDENTIAL_MOUSER_API_KEY)
                .unwrap()
                .as_deref(),
            Some("legacy-mouser")
        );
        assert_eq!(
            catalog
                .get_credential(CREDENTIAL_CSE_PASSWORD)
                .unwrap()
                .as_deref(),
            Some("legacy-cse")
        );
        let raw_db = fs::read(catalog_path()).unwrap();
        for secret in ["legacy-mouser", "legacy-cse"] {
            assert!(
                !raw_db
                    .windows(secret.len())
                    .any(|window| window == secret.as_bytes()),
                "no debe aparecer en texto plano: {secret}"
            );
        }

        let loaded = Config::load().unwrap();
        assert_eq!(loaded.mouser_api_key, "legacy-mouser");
        assert_eq!(loaded.key_source, KeySource::Database);
        assert_eq!(loaded.cse_email, "legacy@example.com");
        assert_eq!(loaded.cse_password, "legacy-cse");
        assert_eq!(loaded.cse_credential_source, KeySource::Database);

        let mut cfg = loaded;
        assert_eq!(
            cfg.save_api_key("nueva-clave-db").unwrap(),
            KeySource::Database
        );
        assert_eq!(
            cfg.save_cse_credentials("user@example.com", "nueva-cse-db")
                .unwrap(),
            KeySource::Database
        );
        let loaded = Config::load().unwrap();
        assert_eq!(loaded.mouser_api_key, "nueva-clave-db");
        assert_eq!(loaded.cse_email, "user@example.com");
        assert_eq!(loaded.cse_password, "nueva-cse-db");
        assert_eq!(loaded.key_source, KeySource::Database);
        assert_eq!(loaded.cse_credential_source, KeySource::Database);
        assert!(!fs::read_to_string(&config_path)
            .unwrap_or_default()
            .contains("nueva-clave-db"));

        cfg.save_api_key("").unwrap();
        cfg.clear_cse_credentials().unwrap();
        let catalog = Catalog::open(&catalog_path()).unwrap();
        assert_eq!(
            catalog.get_credential(CREDENTIAL_MOUSER_API_KEY).unwrap(),
            None
        );
        assert_eq!(catalog.get_credential(CREDENTIAL_CSE_EMAIL).unwrap(), None);
        assert_eq!(
            catalog.get_credential(CREDENTIAL_CSE_PASSWORD).unwrap(),
            None
        );
        let providers = catalog.list_providers().unwrap();
        let mouser = providers.iter().find(|p| p.name == "Mouser").unwrap();
        assert!(mouser.api_key.is_empty());
        let cse = providers
            .iter()
            .find(|p| p.name == "Component Search Engine")
            .unwrap();
        assert!(cse.password.is_empty());
        env::remove_var("KIPARTHUB_CONFIG_DIR");
        env::remove_var("KIPARTHUB_DATA_DIR");
        env::remove_var("KIPARTHUB_DISABLE_KEYRING");
    }

    #[test]
    fn migrate_legacy_dir_copies_files_and_renames_database() {
        let tmp = tempfile::tempdir().unwrap();
        let legacy = tmp.path().join("tecnokey");
        fs::create_dir_all(&legacy).unwrap();
        fs::write(legacy.join("tecnokey.db"), b"sqlite-data").unwrap();
        fs::write(legacy.join("providers.key"), b"key-data").unwrap();
        let current = tmp.path().join("kiparthub");
        migrate_legacy_dir(&legacy, &current, true);
        assert!(current.join("kiparthub.db").is_file());
        assert!(!current.join("tecnokey.db").exists());
        assert!(current.join("providers.key").is_file());
        assert_eq!(
            fs::read(current.join("kiparthub.db")).unwrap(),
            b"sqlite-data"
        );
        // Si el directorio nuevo ya existe, no se sobrescribe.
        fs::write(current.join("providers.key"), b"new-key").unwrap();
        migrate_legacy_dir(&legacy, &current, true);
        assert_eq!(fs::read(current.join("providers.key")).unwrap(), b"new-key");
    }

    #[test]
    fn write_config_object_uses_0600_and_preserves_options() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let mut data = read_config_object(&path).unwrap();
        data.insert("cache_enabled".to_string(), Value::Bool(false));
        write_config_object(&path, &data).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("cache_enabled"));
    }
}

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::config::cache_dir;

/// Caché JSON en disco con caducidad. Nunca debe contener credenciales.
#[derive(Debug, Clone)]
pub struct Cache {
    pub directory: PathBuf,
    pub ttl_seconds: u64,
    pub enabled: bool,
}

impl Cache {
    pub fn new(directory: PathBuf, ttl_seconds: u64, enabled: bool) -> Self {
        Self {
            directory,
            ttl_seconds,
            enabled,
        }
    }

    pub fn from_default_dir(ttl_seconds: u64, enabled: bool) -> Self {
        Self::new(cache_dir(), ttl_seconds, enabled)
    }

    fn path_for(&self, namespace: &str, key_parts: &Value) -> PathBuf {
        let safe_ns: String = namespace
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        let safe_ns = if safe_ns.is_empty() {
            "default".to_string()
        } else {
            safe_ns
        };
        let payload = serde_json::json!([namespace, key_parts]).to_string();
        let mut hasher = Sha256::new();
        hasher.update(payload.as_bytes());
        let digest = hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        self.directory.join(safe_ns).join(format!("{digest}.json"))
    }

    fn now_secs() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }

    pub fn get(&self, namespace: &str, key_parts: &Value) -> Option<Value> {
        if !self.enabled || self.ttl_seconds == 0 {
            return None;
        }
        let path = self.path_for(namespace, key_parts);
        let text = fs::read_to_string(path).ok()?;
        let data: Value = serde_json::from_str(&text).ok()?;
        let timestamp = data.get("timestamp").and_then(Value::as_u64).unwrap_or(0);
        if Self::now_secs().saturating_sub(timestamp) > self.ttl_seconds {
            return None;
        }
        data.get("value").cloned()
    }

    pub fn set(&self, namespace: &str, key_parts: &Value, value: &Value) {
        if !self.enabled || self.ttl_seconds == 0 {
            return;
        }
        let path = self.path_for(namespace, key_parts);
        let Some(parent) = path.parent() else {
            return;
        };
        if fs::create_dir_all(parent).is_err() {
            return;
        }
        let tmp = path.with_extension("tmp");
        let payload = serde_json::json!({
            "timestamp": Self::now_secs(),
            "value": value,
        });
        if fs::write(&tmp, payload.to_string()).is_ok() {
            let _ = fs::rename(tmp, path);
        }
    }

    pub fn clear(&self) -> usize {
        clear_json_recursive(&self.directory)
    }
}

fn clear_json_recursive(dir: &Path) -> usize {
    let mut removed = 0;
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            removed += clear_json_recursive(&path);
        } else if path.extension().and_then(|e| e.to_str()) == Some("json")
            && fs::remove_file(&path).is_ok()
        {
            removed += 1;
        }
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_roundtrip_and_clear() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Cache::new(dir.path().to_path_buf(), 600, true);
        let key = serde_json::json!(["search", "/api/v1/search/keyword", "ne555p", 25]);
        let value = serde_json::json!({"ok": true});
        cache.set("mouser", &key, &value);
        assert_eq!(cache.get("mouser", &key), Some(value));
        assert_eq!(cache.clear(), 1);
        assert_eq!(cache.get("mouser", &key), None);
    }

    #[test]
    fn expired_or_disabled_cache_returns_none() {
        let dir = tempfile::tempdir().unwrap();
        let cache = Cache::new(dir.path().to_path_buf(), 0, true);
        let key = serde_json::json!([]);
        cache.set("mouser", &key, &serde_json::json!(1));
        assert_eq!(cache.get("mouser", &key), None);
        let disabled = Cache::new(dir.path().to_path_buf(), 600, false);
        disabled.set("mouser", &key, &serde_json::json!(1));
        assert_eq!(disabled.get("mouser", &key), None);
    }
}

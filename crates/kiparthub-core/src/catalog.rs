use std::fs;
use std::path::Path;
use std::sync::Mutex;

use rusqlite::{params, Connection, OptionalExtension};

use crate::error::{KiparThubError, Result};
use crate::models::{
    now_iso, Component, ImportRecord, ImportReport, LifecycleStatus, ProjectSummary,
};
use crate::providers::{decrypt_secret, encrypt_secret, ProviderConfig, ProviderInput};

const MIGRATIONS: &[&str] = &[
    // 1: esquema inicial del catálogo local y el historial.
    r#"
    CREATE TABLE IF NOT EXISTS components (
        component_key TEXT PRIMARY KEY,
        mpn TEXT NOT NULL DEFAULT '',
        manufacturer TEXT NOT NULL DEFAULT '',
        description TEXT NOT NULL DEFAULT '',
        lifecycle TEXT NOT NULL DEFAULT 'unknown',
        source TEXT NOT NULL DEFAULT '',
        datasheet_url TEXT NOT NULL DEFAULT '',
        package TEXT NOT NULL DEFAULT '',
        imported INTEGER NOT NULL DEFAULT 0,
        last_queried_at TEXT NOT NULL DEFAULT '',
        data_json TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS imports (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        component_key TEXT NOT NULL,
        mpn TEXT NOT NULL DEFAULT '',
        manufacturer TEXT NOT NULL DEFAULT '',
        project_dir TEXT NOT NULL DEFAULT '',
        imported_at TEXT NOT NULL DEFAULT '',
        provider TEXT NOT NULL DEFAULT '',
        lifecycle TEXT NOT NULL DEFAULT 'unknown',
        report_json TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS projects (
        path TEXT PRIMARY KEY,
        name TEXT NOT NULL DEFAULT '',
        last_opened_at TEXT NOT NULL DEFAULT ''
    );
    "#,
    // 2: proveedores de componentes configurables (secretos cifrados).
    r#"
    CREATE TABLE IF NOT EXISTS providers (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        name TEXT NOT NULL UNIQUE,
        kind TEXT NOT NULL DEFAULT 'mouser',
        url TEXT NOT NULL DEFAULT '',
        username TEXT NOT NULL DEFAULT '',
        email TEXT NOT NULL DEFAULT '',
        password TEXT NOT NULL DEFAULT '',
        api_key TEXT NOT NULL DEFAULT '',
        enabled INTEGER NOT NULL DEFAULT 1,
        supports_datasheet INTEGER NOT NULL DEFAULT 1,
        supports_footprint INTEGER NOT NULL DEFAULT 0,
        supports_3d INTEGER NOT NULL DEFAULT 0,
        supports_pinout INTEGER NOT NULL DEFAULT 0,
        created_at TEXT NOT NULL DEFAULT '',
        updated_at TEXT NOT NULL DEFAULT ''
    );
    INSERT OR IGNORE INTO providers
        (name, kind, url, username, email, password, api_key, enabled,
         supports_datasheet, supports_footprint, supports_3d, supports_pinout, created_at, updated_at)
    VALUES
        ('Mouser', 'mouser', 'https://api.mouser.com', '', '', '', '', 1, 1, 0, 0, 0, datetime('now'), datetime('now')),
        ('Component Search Engine', 'cse', 'https://componentsearchengine.com', '', '', '', '', 1, 1, 1, 1, 1, datetime('now'), datetime('now'));
    "#,
    // 3: proveedor DigiKey (Product Information V4, OAuth2 client_credentials).
    r#"
    INSERT OR IGNORE INTO providers
        (name, kind, url, username, email, password, api_key, enabled,
         supports_datasheet, supports_footprint, supports_3d, supports_pinout, created_at, updated_at)
    VALUES
        ('DigiKey', 'digikey', 'https://api.digikey.com', '', '', '', '', 1, 1, 0, 0, 0, datetime('now'), datetime('now'));
    "#,
    // 4: credenciales globales de la aplicación (Mouser/CSE), cifradas en SQLite.
    r#"
    CREATE TABLE IF NOT EXISTS app_credentials (
        name TEXT PRIMARY KEY,
        value TEXT NOT NULL DEFAULT '',
        updated_at TEXT NOT NULL DEFAULT ''
    );
    "#,
    // 5: proveedor Farnell / Element14 API v1.5.
    r#"
    INSERT OR IGNORE INTO providers
        (name, kind, url, username, email, password, api_key, enabled,
         supports_datasheet, supports_footprint, supports_3d, supports_pinout, created_at, updated_at)
    VALUES
        ('Farnell', 'farnell', 'https://api.element14.com', 'es.farnell.com', '', '', '', 1, 1, 0, 0, 0, datetime('now'), datetime('now'));
    "#,
];

/// Catálogo local SQLite con migraciones incrementales.
pub struct Catalog {
    conn: Mutex<Connection>,
}

impl Catalog {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                KiparThubError::Database(format!(
                    "No se pudo crear el directorio de datos {}: {e}",
                    parent.display()
                ))
            })?;
        }
        let conn = Connection::open(path).map_err(|e| {
            KiparThubError::Database(format!(
                "No se pudo abrir la base de datos {}: {e}",
                path.display()
            ))
        })?;
        let catalog = Self {
            conn: Mutex::new(conn),
        };
        catalog.migrate()?;
        Ok(catalog)
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        let catalog = Self {
            conn: Mutex::new(conn),
        };
        catalog.migrate()?;
        Ok(catalog)
    }

    fn migrate(&self) -> Result<()> {
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS schema_migrations (
                version INTEGER PRIMARY KEY,
                applied_at TEXT NOT NULL
            );",
        )?;
        let current: i64 = conn.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |row| row.get(0),
        )?;
        for (index, sql) in MIGRATIONS.iter().enumerate() {
            let version = (index + 1) as i64;
            if version > current {
                let tx = conn.transaction()?;
                tx.execute_batch(sql)?;
                tx.execute(
                    "INSERT INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
                    params![version, now_iso()],
                )?;
                tx.commit()?;
            }
        }
        Ok(())
    }

    pub fn schema_version(&self) -> Result<i64> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        Ok(conn.query_row(
            "SELECT COALESCE(MAX(version), 0) FROM schema_migrations",
            [],
            |row| row.get(0),
        )?)
    }

    /// Guarda o actualiza un componente consultado sin marcarlo como importado.
    pub fn upsert_component(&self, component: &Component) -> Result<()> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let json = serde_json::to_string(component).map_err(|e| {
            KiparThubError::Database(format!("No se pudo serializar el componente: {e}"))
        })?;
        let now = now_iso();
        conn.execute(
            "INSERT INTO components (
                component_key, mpn, manufacturer, description, lifecycle, source,
                datasheet_url, package, last_queried_at, data_json
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
            ON CONFLICT(component_key) DO UPDATE SET
                mpn = excluded.mpn,
                manufacturer = excluded.manufacturer,
                description = excluded.description,
                lifecycle = excluded.lifecycle,
                source = excluded.source,
                datasheet_url = excluded.datasheet_url,
                package = excluded.package,
                last_queried_at = excluded.last_queried_at,
                data_json = excluded.data_json",
            params![
                component.key(),
                component.mpn,
                component.manufacturer,
                component.description,
                component.lifecycle.as_str(),
                component.provider,
                component.datasheet_url,
                component.package_name(),
                now,
                json
            ],
        )?;
        Ok(())
    }

    pub fn mark_imported(&self, component: &Component) -> Result<()> {
        self.upsert_component(component)?;
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        conn.execute(
            "UPDATE components SET imported = 1 WHERE component_key = ?1",
            params![component.key()],
        )?;
        Ok(())
    }

    pub fn record_import(&self, record: &ImportRecord) -> Result<i64> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let report_json = serde_json::to_string(&record.report).map_err(|e| {
            KiparThubError::Database(format!("No se pudo serializar el informe: {e}"))
        })?;
        conn.execute(
            "INSERT INTO imports (
                component_key, mpn, manufacturer, project_dir, imported_at,
                provider, lifecycle, report_json
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                record.component_key,
                record.mpn,
                record.manufacturer,
                record.project_dir,
                record.imported_at,
                record.provider,
                record.lifecycle.as_str(),
                report_json
            ],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn list_history(&self, limit: usize) -> Result<Vec<ImportRecord>> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = conn.prepare(
            "SELECT id, component_key, mpn, manufacturer, project_dir, imported_at,
                    provider, lifecycle, report_json
             FROM imports ORDER BY id DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |row| {
            let lifecycle: String = row.get(7)?;
            let report_json: String = row.get(8)?;
            let report: ImportReport = serde_json::from_str(&report_json).unwrap_or_default();
            Ok(ImportRecord {
                id: row.get(0)?,
                component_key: row.get(1)?,
                mpn: row.get(2)?,
                manufacturer: row.get(3)?,
                project_dir: row.get(4)?,
                imported_at: row.get(5)?,
                provider: row.get(6)?,
                lifecycle: LifecycleStatus::from_str_lossy(&lifecycle),
                report,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    pub fn list_imported_components(&self) -> Result<Vec<Component>> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = conn.prepare(
            "SELECT data_json FROM components WHERE imported = 1 ORDER BY mpn COLLATE NOCASE",
        )?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            let text = row?;
            if let Ok(component) = serde_json::from_str::<Component>(&text) {
                out.push(component);
            }
        }
        Ok(out)
    }

    pub fn components_for_project(&self, project_dir: &str) -> Result<Vec<Component>> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = conn.prepare(
            "SELECT DISTINCT c.data_json
             FROM components c
             INNER JOIN imports i ON i.component_key = c.component_key
             WHERE i.project_dir = ?1
             ORDER BY c.mpn COLLATE NOCASE",
        )?;
        let rows = stmt.query_map(params![project_dir], |row| row.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            let text = row?;
            if let Ok(component) = serde_json::from_str::<Component>(&text) {
                out.push(component);
            }
        }
        Ok(out)
    }

    /// Elimina únicamente componentes consultados que nunca se importaron.
    /// No toca proyectos, archivos KiCad ni historial.
    pub fn clear_consulted_cache(&self) -> Result<usize> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let removed = conn.execute("DELETE FROM components WHERE imported = 0", [])?;
        Ok(removed)
    }

    fn provider_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ProviderConfig> {
        let password_raw: String = row.get(6)?;
        let api_key_raw: String = row.get(7)?;
        Ok(ProviderConfig {
            id: row.get(0)?,
            name: row.get(1)?,
            kind: row.get(2)?,
            url: row.get(3)?,
            username: row.get(4)?,
            email: row.get(5)?,
            password: String::new(),
            api_key: String::new(),
            enabled: row.get::<_, i64>(8)? != 0,
            supports_datasheet: row.get::<_, i64>(9)? != 0,
            supports_footprint: row.get::<_, i64>(10)? != 0,
            supports_3d: row.get::<_, i64>(11)? != 0,
            supports_pinout: row.get::<_, i64>(12)? != 0,
        })
        .map(|mut provider| {
            provider.password = decrypt_secret(&password_raw).unwrap_or_default();
            provider.api_key = decrypt_secret(&api_key_raw).unwrap_or_default();
            provider
        })
    }

    pub fn list_providers(&self) -> Result<Vec<ProviderConfig>> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = conn.prepare(
            "SELECT id, name, kind, url, username, email, password, api_key, enabled,
                    supports_datasheet, supports_footprint, supports_3d, supports_pinout
             FROM providers ORDER BY id",
        )?;
        let rows = stmt.query_map([], Self::provider_from_row)?;
        let mut providers = Vec::new();
        for row in rows {
            providers.push(row?);
        }
        Ok(providers)
    }

    pub fn get_provider(&self, id: i64) -> Result<Option<ProviderConfig>> {
        Ok(self.list_providers()?.into_iter().find(|p| p.id == id))
    }

    /// Crea o actualiza un proveedor. Si en edición `password` o `api_key`
    /// están vacíos, se conservan los secretos existentes.
    pub fn save_provider(&self, input: &ProviderInput) -> Result<ProviderConfig> {
        let name = input.name.trim();
        if name.is_empty() {
            return Err(KiparThubError::Validation(
                "El nombre del proveedor es obligatorio.".to_string(),
            ));
        }
        let kind = match input.kind.trim().to_lowercase().as_str() {
            "mouser" => "mouser",
            "cse" | "samacsys" => "cse",
            "digikey" | "digi-key" | "digi_key" => "digikey",
            "farnell" | "element14" | "element-14" | "newark" => "farnell",
            "generic" | "generico" | "genérico" => "generic",
            other => {
                return Err(KiparThubError::Validation(format!(
                    "Tipo de proveedor no compatible: {other}. Usa mouser, cse, digikey, farnell o generic."
                )))
            }
        };
        let url = input.url.trim();
        if url.is_empty() && kind != "generic" {
            return Err(KiparThubError::Validation(
                "La URL del proveedor es obligatoria.".to_string(),
            ));
        }
        if kind == "generic" && url.is_empty() {
            return Err(KiparThubError::Validation(
                "El proveedor genérico necesita una URL de búsqueda (puede usar {query}, {api_key}, {username}, {email})."
                    .to_string(),
            ));
        }
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let existing: Option<(i64, String, String)> = if let Some(id) = input.id {
            conn.query_row(
                "SELECT id, password, api_key FROM providers WHERE id = ?1",
                params![id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .ok()
        } else {
            None
        };
        let existing_password = existing
            .as_ref()
            .map(|(_, stored, _)| decrypt_secret(stored).unwrap_or_default())
            .unwrap_or_default();
        let existing_api_key = existing
            .as_ref()
            .map(|(_, _, stored)| decrypt_secret(stored).unwrap_or_default())
            .unwrap_or_default();
        let password = if input.password.is_empty() {
            existing_password
        } else {
            input.password.clone()
        };
        let api_key = if input.api_key.is_empty() {
            existing_api_key
        } else {
            input.api_key.clone()
        };
        let password_enc = encrypt_secret(&password)?;
        let api_key_enc = encrypt_secret(&api_key)?;
        let now = now_iso();
        let enabled = if input.enabled { 1 } else { 0 };
        let supported = |value: bool| if value { 1 } else { 0 };
        let id = if let Some((id, _, _)) = existing {
            conn.execute(
                "UPDATE providers SET name=?1, kind=?2, url=?3, username=?4, email=?5,
                    password=?6, api_key=?7, enabled=?8, supports_datasheet=?9,
                    supports_footprint=?10, supports_3d=?11, supports_pinout=?12, updated_at=?13
                 WHERE id=?14",
                params![
                    name,
                    kind,
                    url,
                    input.username.trim(),
                    input.email.trim(),
                    password_enc,
                    api_key_enc,
                    enabled,
                    supported(input.supports_datasheet),
                    supported(input.supports_footprint),
                    supported(input.supports_3d),
                    supported(input.supports_pinout),
                    now,
                    id
                ],
            )
            .map_err(|e| {
                if e.to_string().contains("UNIQUE") {
                    KiparThubError::Validation(format!("Ya existe un proveedor llamado {name}."))
                } else {
                    KiparThubError::from(e)
                }
            })?;
            id
        } else {
            conn.execute(
                "INSERT INTO providers
                    (name, kind, url, username, email, password, api_key, enabled,
                     supports_datasheet, supports_footprint, supports_3d, supports_pinout, created_at, updated_at)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?13)",
                params![
                    name,
                    kind,
                    url,
                    input.username.trim(),
                    input.email.trim(),
                    password_enc,
                    api_key_enc,
                    enabled,
                    supported(input.supports_datasheet),
                    supported(input.supports_footprint),
                    supported(input.supports_3d),
                    supported(input.supports_pinout),
                    now
                ],
            )
            .map_err(|e| {
                if e.to_string().contains("UNIQUE") {
                    KiparThubError::Validation(format!("Ya existe un proveedor llamado {name}."))
                } else {
                    KiparThubError::from(e)
                }
            })?;
            conn.last_insert_rowid()
        };
        drop(conn);
        // Mantener sincronizadas las credenciales globales en SQLite cuando se
        // edita el proveedor Mouser/CSE desde la pestaña Proveedores.
        if kind == "mouser" && !api_key.is_empty() {
            let _ = self
                .set_credentials(&[(crate::config::CREDENTIAL_MOUSER_API_KEY, api_key.as_str())]);
        }
        if kind == "cse" && !input.email.trim().is_empty() && !password.is_empty() {
            let _ = self.set_credentials(&[
                (crate::config::CREDENTIAL_CSE_EMAIL, input.email.trim()),
                (crate::config::CREDENTIAL_CSE_PASSWORD, password.as_str()),
            ]);
        }
        Ok(ProviderConfig {
            id,
            name: name.to_string(),
            kind: kind.to_string(),
            url: url.to_string(),
            username: input.username.trim().to_string(),
            email: input.email.trim().to_string(),
            password,
            api_key,
            enabled: input.enabled,
            supports_datasheet: input.supports_datasheet,
            supports_footprint: input.supports_footprint,
            supports_3d: input.supports_3d,
            supports_pinout: input.supports_pinout,
        })
    }

    pub fn delete_provider(&self, id: i64) -> Result<bool> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let removed = conn.execute("DELETE FROM providers WHERE id = ?1", params![id])?;
        Ok(removed > 0)
    }

    /// Lee una credencial global de la aplicación (descifrada). Vacía/ausente => None.
    pub fn get_credential(&self, name: &str) -> Result<Option<String>> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let stored: Option<String> = conn
            .query_row(
                "SELECT value FROM app_credentials WHERE name = ?1",
                params![name],
                |row| row.get(0),
            )
            .optional()?;
        match stored {
            Some(value) if !value.is_empty() => Ok(Some(decrypt_secret(&value)?)),
            _ => Ok(None),
        }
    }

    /// Guarda o elimina (valor vacío) credenciales globales de forma atómica.
    /// Los valores nunca se guardan en texto plano en SQLite.
    pub fn set_credentials(&self, entries: &[(&str, &str)]) -> Result<()> {
        let now = now_iso();
        let mut prepared = Vec::with_capacity(entries.len());
        for (name, value) in entries {
            let name = name.trim();
            if name.is_empty() {
                return Err(KiparThubError::Validation(
                    "El nombre de la credencial global no puede estar vacío.".to_string(),
                ));
            }
            let encrypted = if value.is_empty() {
                String::new()
            } else {
                encrypt_secret(value)?
            };
            prepared.push((name.to_string(), encrypted));
        }
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn.transaction()?;
        for (name, encrypted) in &prepared {
            if encrypted.is_empty() {
                tx.execute("DELETE FROM app_credentials WHERE name = ?1", params![name])?;
            } else {
                tx.execute(
                    "INSERT INTO app_credentials (name, value, updated_at) VALUES (?1, ?2, ?3)
                     ON CONFLICT(name) DO UPDATE SET
                        value = excluded.value, updated_at = excluded.updated_at",
                    params![name, encrypted, now],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn delete_credentials(&self, names: &[&str]) -> Result<()> {
        let mut conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let tx = conn.transaction()?;
        for name in names {
            tx.execute("DELETE FROM app_credentials WHERE name = ?1", params![name])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Sincroniza (solo visualizacion/coherencia) las credenciales del proveedor
    /// sembrado con las credenciales globales. `None` conserva el valor actual;
    /// `Some("")` lo borra.
    pub fn update_provider_credentials_by_name(
        &self,
        name: &str,
        email: Option<&str>,
        password: Option<&str>,
        api_key: Option<&str>,
    ) -> Result<bool> {
        let encrypt_opt = |value: Option<&str>| -> Result<Option<String>> {
            match value {
                None => Ok(None),
                Some("") => Ok(Some(String::new())),
                Some(text) => Ok(Some(encrypt_secret(text)?)),
            }
        };
        // El email del proveedor se muestra en la interfaz y se guarda en claro
        // (igual que en `save_provider`); contraseña y API key van cifradas.
        let email = email.map(str::to_string);
        let password = encrypt_opt(password)?;
        let api_key = encrypt_opt(api_key)?;
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let updated = conn.execute(
            "UPDATE providers SET
                email = COALESCE(?1, email),
                password = COALESCE(?2, password),
                api_key = COALESCE(?3, api_key),
                updated_at = ?4
             WHERE name = ?5",
            params![email, password, api_key, now_iso(), name],
        )?;
        Ok(updated > 0)
    }

    pub fn touch_project(&self, path: &str, name: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        conn.execute(
            "INSERT INTO projects (path, name, last_opened_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(path) DO UPDATE SET name = excluded.name, last_opened_at = excluded.last_opened_at",
            params![path, name, now_iso()],
        )?;
        Ok(())
    }

    pub fn recent_projects(&self, limit: usize) -> Result<Vec<ProjectSummary>> {
        let conn = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        let mut stmt = conn.prepare(
            "SELECT path, name, last_opened_at FROM projects
             ORDER BY last_opened_at DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |row| {
            Ok(ProjectSummary {
                path: row.get(0)?,
                name: row.get(1)?,
                last_opened_at: row.get(2)?,
            })
        })?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{now_iso, LifecycleStatus};

    #[test]
    fn migrations_and_history_work() {
        let catalog = Catalog::open_in_memory().unwrap();
        assert_eq!(catalog.schema_version().unwrap(), 5);
        assert_eq!(catalog.list_providers().unwrap().len(), 4);
        let component = Component {
            provider: "mouser".into(),
            mpn: "NE555P".into(),
            lifecycle: LifecycleStatus::Active,
            ..Default::default()
        };
        catalog.upsert_component(&component).unwrap();
        assert!(catalog.list_imported_components().unwrap().is_empty());
        catalog.mark_imported(&component).unwrap();
        let imported = catalog.list_imported_components().unwrap();
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].mpn, "NE555P");

        let report = ImportReport {
            mpn: "NE555P".into(),
            ..Default::default()
        };
        let record = ImportRecord {
            component_key: component.key(),
            mpn: "NE555P".into(),
            manufacturer: String::new(),
            project_dir: "/tmp/p".into(),
            imported_at: now_iso(),
            provider: "mouser".into(),
            lifecycle: LifecycleStatus::Active,
            report,
            ..Default::default()
        };
        catalog.record_import(&record).unwrap();
        assert_eq!(catalog.list_history(10).unwrap().len(), 1);
        assert_eq!(catalog.components_for_project("/tmp/p").unwrap().len(), 1);
        assert_eq!(catalog.clear_consulted_cache().unwrap(), 0);
    }

    #[test]
    fn provider_store_persists_encrypted_secrets_and_preserves_on_blank_update() {
        crate::providers::use_test_master_key();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tecnokey.db");
        {
            let catalog = Catalog::open(&path).unwrap();
            let seeded = catalog.list_providers().unwrap();
            assert_eq!(seeded.len(), 4);
            assert!(seeded.iter().any(|p| p.kind == "mouser"));
            assert!(seeded.iter().any(|p| p.kind == "cse"));
            assert!(seeded.iter().any(|p| p.kind == "digikey"));
            assert!(seeded.iter().any(|p| p.kind == "farnell"));

            let saved = catalog
                .save_provider(&ProviderInput {
                    id: None,
                    name: "Proveedor Test".into(),
                    kind: "generic".into(),
                    url: "https://api.example.test/search?q={query}".into(),
                    username: "usuario".into(),
                    email: "user@example.com".into(),
                    password: "secreto-plain".into(),
                    api_key: "api-key-plain".into(),
                    enabled: true,
                    supports_datasheet: true,
                    supports_footprint: true,
                    supports_3d: true,
                    supports_pinout: true,
                })
                .unwrap();
            assert_eq!(saved.password, "secreto-plain");
            assert_eq!(saved.api_key, "api-key-plain");
            let view = saved.to_view();
            assert!(view.has_password && view.has_api_key);
            assert!(saved.password != "secreto-plain" || view.has_password);

            // Actualizar con secretos vacíos conserva los existentes.
            let updated = catalog
                .save_provider(&ProviderInput {
                    id: Some(saved.id),
                    name: "Proveedor Test".into(),
                    kind: "generic".into(),
                    url: "https://api.example.test/v2?q={query}".into(),
                    username: "usuario".into(),
                    email: "user@example.com".into(),
                    password: String::new(),
                    api_key: String::new(),
                    enabled: true,
                    supports_datasheet: true,
                    supports_footprint: false,
                    supports_3d: true,
                    supports_pinout: false,
                })
                .unwrap();
            assert_eq!(updated.password, "secreto-plain");
            assert_eq!(updated.api_key, "api-key-plain");
            assert!(!updated.supports_footprint);
            assert_eq!(catalog.list_providers().unwrap().len(), 5);
        }
        // Los secretos deben estar cifrados en el archivo SQLite.
        let conn = Connection::open(&path).unwrap();
        let (password, api_key): (String, String) = conn
            .query_row(
                "SELECT password, api_key FROM providers WHERE name = 'Proveedor Test'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert!(password.starts_with("enc:v1:"));
        assert!(api_key.starts_with("enc:v1:"));
        assert!(!password.contains("secreto-plain"));
        assert!(!api_key.contains("api-key-plain"));
        drop(conn);
        let catalog = Catalog::open(&path).unwrap();
        let loaded = catalog
            .list_providers()
            .unwrap()
            .into_iter()
            .find(|p| p.name == "Proveedor Test")
            .unwrap();
        assert_eq!(loaded.password, "secreto-plain");
        assert_eq!(loaded.api_key, "api-key-plain");
        assert!(catalog.delete_provider(loaded.id).unwrap());
        assert_eq!(catalog.list_providers().unwrap().len(), 4);
    }

    #[test]
    fn global_credentials_are_encrypted_and_sync_seeded_provider() {
        crate::providers::use_test_master_key();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("tecnokey.db");
        {
            let catalog = Catalog::open(&path).unwrap();
            assert_eq!(catalog.get_credential("mouser_api_key").unwrap(), None);
            catalog
                .set_credentials(&[
                    ("mouser_api_key", "mouser-global-secret"),
                    ("cse_email", "cse@example.com"),
                    ("cse_password", "cse-global-secret"),
                ])
                .unwrap();
            assert_eq!(
                catalog.get_credential("mouser_api_key").unwrap().as_deref(),
                Some("mouser-global-secret")
            );
            assert_eq!(
                catalog.get_credential("cse_email").unwrap().as_deref(),
                Some("cse@example.com")
            );
            assert_eq!(
                catalog.get_credential("cse_password").unwrap().as_deref(),
                Some("cse-global-secret")
            );
            assert!(catalog
                .update_provider_credentials_by_name(
                    "Mouser",
                    None,
                    None,
                    Some("mouser-global-secret"),
                )
                .unwrap());
            assert!(catalog
                .update_provider_credentials_by_name(
                    "Component Search Engine",
                    Some("cse@example.com"),
                    Some("cse-global-secret"),
                    None,
                )
                .unwrap());
        }
        let conn = Connection::open(&path).unwrap();
        let rows: Vec<(String, String)> = conn
            .prepare("SELECT name, value FROM app_credentials ORDER BY name")
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .map(|row| row.unwrap())
            .collect();
        assert_eq!(rows.len(), 3);
        for (name, value) in &rows {
            assert!(value.starts_with("enc:v1:"), "{name} debe estar cifrado");
            assert!(!value.contains("mouser-global-secret"));
            assert!(!value.contains("cse-global-secret"));
            assert!(!value.contains("cse@example.com"));
        }
        drop(conn);
        let catalog = Catalog::open(&path).unwrap();
        let providers = catalog.list_providers().unwrap();
        let mouser = providers.iter().find(|p| p.name == "Mouser").unwrap();
        assert_eq!(mouser.api_key, "mouser-global-secret");
        let cse = providers
            .iter()
            .find(|p| p.name == "Component Search Engine")
            .unwrap();
        assert_eq!(cse.email, "cse@example.com");
        assert_eq!(cse.password, "cse-global-secret");
        catalog.delete_credentials(&["mouser_api_key"]).unwrap();
        assert_eq!(catalog.get_credential("mouser_api_key").unwrap(), None);
        assert_eq!(
            catalog.get_credential("cse_password").unwrap().as_deref(),
            Some("cse-global-secret")
        );
    }

    #[test]
    fn clearing_cache_preserves_imported_components() {
        let catalog = Catalog::open_in_memory().unwrap();
        let consulted = Component {
            mpn: "CONSULTED".into(),
            ..Default::default()
        };
        let imported = Component {
            mpn: "IMPORTED".into(),
            ..Default::default()
        };
        catalog.upsert_component(&consulted).unwrap();
        catalog.mark_imported(&imported).unwrap();
        assert_eq!(catalog.clear_consulted_cache().unwrap(), 1);
        let left = catalog.list_imported_components().unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].mpn, "IMPORTED");
    }
}

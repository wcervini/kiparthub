use std::collections::{BTreeMap, BTreeSet};

use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::lifecycle::status_label;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LifecycleStatus {
    Active,
    Preferred,
    New,
    Nrnd,
    LastTimeBuy,
    Eol,
    Obsolete,
    Discontinued,
    #[default]
    Unknown,
}

impl LifecycleStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Preferred => "preferred",
            Self::New => "new",
            Self::Nrnd => "nrnd",
            Self::LastTimeBuy => "last_time_buy",
            Self::Eol => "eol",
            Self::Obsolete => "obsolete",
            Self::Discontinued => "discontinued",
            Self::Unknown => "unknown",
        }
    }

    pub fn from_str_lossy(value: &str) -> Self {
        match value {
            "active" => Self::Active,
            "preferred" => Self::Preferred,
            "new" => Self::New,
            "nrnd" => Self::Nrnd,
            "last_time_buy" => Self::LastTimeBuy,
            "eol" => Self::Eol,
            "obsolete" => Self::Obsolete,
            "discontinued" => Self::Discontinued,
            _ => Self::Unknown,
        }
    }

    pub fn label(&self) -> String {
        status_label(*self)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct PriceBreak {
    pub quantity: u32,
    pub price: Option<f64>,
    #[serde(default)]
    pub currency: String,
    #[serde(default)]
    pub price_text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Alternative {
    pub mpn: String,
    #[serde(default)]
    pub manufacturer: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub lifecycle: LifecycleStatus,
    #[serde(default)]
    pub lifecycle_raw: String,
    #[serde(default)]
    pub stock: Option<i64>,
    #[serde(default)]
    pub price_text: String,
    #[serde(default)]
    pub differences: Vec<String>,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub verified_at: String,
    #[serde(default)]
    pub compatibility_note: String,
}

impl Alternative {
    pub fn is_active(&self) -> bool {
        matches!(
            self.lifecycle,
            LifecycleStatus::Active | LifecycleStatus::Preferred | LifecycleStatus::New
        )
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct Component {
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub provider_label: String,
    #[serde(default)]
    pub mpn: String,
    #[serde(default)]
    pub manufacturer: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub datasheet_url: String,
    #[serde(default)]
    pub purchase_url: String,
    #[serde(default)]
    pub image_url: String,
    #[serde(default)]
    pub provider_part_number: String,
    #[serde(default)]
    pub lifecycle: LifecycleStatus,
    #[serde(default)]
    pub lifecycle_raw: String,
    #[serde(default)]
    pub lifecycle_source: String,
    #[serde(default)]
    pub lifecycle_verified_at: String,
    #[serde(default)]
    pub lifecycle_notes: String,
    #[serde(default)]
    pub stock: Option<i64>,
    #[serde(default)]
    pub stock_text: String,
    #[serde(default)]
    pub price_breaks: Vec<PriceBreak>,
    #[serde(default)]
    pub currency: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub attributes: BTreeMap<String, String>,
    #[serde(default)]
    pub suggested_replacements: Vec<String>,
    #[serde(default)]
    pub alternatives: Vec<Alternative>,
    #[serde(default)]
    pub has_symbol: bool,
    #[serde(default)]
    pub has_footprint: bool,
    #[serde(default)]
    pub has_3d_model: bool,
    #[serde(default)]
    pub symbol_name: String,
    #[serde(default)]
    pub footprint_name: String,
    #[serde(default)]
    pub source_url: String,
    #[serde(default)]
    pub license_note: String,
    #[serde(default)]
    pub lead_time: String,
    #[serde(default)]
    pub package: String,
    #[serde(default)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

impl Component {
    pub fn key(&self) -> String {
        let base = if self.mpn.is_empty() {
            &self.provider_part_number
        } else {
            &self.mpn
        };
        normalize_mpn_key(base)
    }

    pub fn has_datasheet(&self) -> bool {
        !self.datasheet_url.is_empty()
    }

    pub fn price_summary(&self) -> String {
        let Some(first) = self.price_breaks.first() else {
            return "—".to_string();
        };
        let text = if !first.price_text.is_empty() {
            first.price_text.clone()
        } else if let Some(price) = first.price {
            format!("{price:.2} {}", first.currency).trim().to_string()
        } else {
            String::new()
        };
        if text.is_empty() {
            "—".to_string()
        } else {
            format!("desde {text}")
        }
    }

    pub fn resources_summary(&self) -> String {
        let mut parts = Vec::new();
        if self.has_datasheet() {
            parts.push("Datasheet");
        }
        if self.has_symbol {
            parts.push("Símbolo");
        }
        if self.has_footprint {
            parts.push("Footprint");
        }
        if self.has_3d_model {
            parts.push("3D");
        }
        if parts.is_empty() {
            "Sin recursos CAD".to_string()
        } else {
            parts.join(", ")
        }
    }

    pub fn package_name(&self) -> String {
        if !self.package.is_empty() {
            return self.package.clone();
        }
        for key in ["Package / Case", "Package", "Supplier Device Package"] {
            if let Some(value) = self.attributes.get(key) {
                if !value.is_empty() {
                    return value.clone();
                }
            }
        }
        String::new()
    }
}

pub fn normalize_mpn_key(value: &str) -> String {
    value
        .chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_uppercase())
        .collect()
}

pub fn now_iso() -> String {
    Utc::now().format("%Y-%m-%dT%H:%M:%S+00:00").to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct FilterOptions {
    pub active_only: bool,
    pub include_obsolete: bool,
    pub required_resources: BTreeSet<String>,
    pub require_stock: bool,
    pub sort_by: String,
}

impl Default for FilterOptions {
    fn default() -> Self {
        Self {
            active_only: true,
            include_obsolete: false,
            required_resources: BTreeSet::new(),
            require_stock: false,
            sort_by: "relevance".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SearchOutcome {
    pub results: Vec<Component>,
    pub hidden_notices: Vec<String>,
    pub total_raw: usize,
    pub provider: String,
    pub provider_message: String,
    pub from_cache: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ImportReport {
    pub component_key: String,
    pub mpn: String,
    pub manufacturer: String,
    pub project_dir: String,
    pub imported_at: String,
    #[serde(default)]
    pub symbol_imported: bool,
    #[serde(default)]
    pub footprint_imported: bool,
    #[serde(default)]
    pub model_imported: bool,
    #[serde(default)]
    pub datasheet_imported: bool,
    #[serde(default)]
    pub updated_existing: bool,
    #[serde(default)]
    pub datasheet_url: String,
    #[serde(default)]
    pub datasheet_local: String,
    #[serde(default)]
    pub symbol_library: String,
    #[serde(default)]
    pub footprint_library: String,
    #[serde(default)]
    pub footprint_ref: String,
    #[serde(default)]
    pub symbol_ref: String,
    #[serde(default)]
    pub model_path: String,
    #[serde(default)]
    pub warnings: Vec<String>,
    #[serde(default)]
    pub errors: Vec<String>,
    #[serde(default)]
    pub model_checks: Vec<String>,
    #[serde(default)]
    pub extras: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    pub dry_run: bool,
    #[serde(default)]
    pub created_files: Vec<String>,
    #[serde(default)]
    pub modified_files: Vec<String>,
    #[serde(default)]
    pub backups: Vec<String>,
}

impl ImportReport {
    pub fn summary(&self) -> String {
        let mut lines = vec![
            format!(
                "Componente: {} ({})",
                self.mpn,
                if self.manufacturer.is_empty() {
                    "fabricante desconocido"
                } else {
                    &self.manufacturer
                }
            ),
            format!("Proyecto: {}", self.project_dir),
            format!(
                "Símbolo: {}",
                if self.symbol_imported { "sí" } else { "no" }
            ),
            format!(
                "Footprint: {}",
                if self.footprint_imported { "sí" } else { "no" }
            ),
            format!(
                "Modelo 3D: {}",
                if self.model_imported { "sí" } else { "no" }
            ),
            format!(
                "Datasheet: {}",
                if self.datasheet_imported { "sí" } else { "no" }
            ),
        ];
        if self.dry_run {
            lines.push("Modo: simulación (--dry-run), sin escribir archivos.".to_string());
        }
        if !self.created_files.is_empty() {
            lines.push("Archivos a crear/creados:".to_string());
            lines.extend(self.created_files.iter().map(|f| format!("  - {f}")));
        }
        if !self.modified_files.is_empty() {
            lines.push("Archivos a modificar/modificados:".to_string());
            lines.extend(self.modified_files.iter().map(|f| format!("  - {f}")));
        }
        if !self.warnings.is_empty() {
            lines.push("Advertencias:".to_string());
            lines.extend(self.warnings.iter().map(|w| format!("  - {w}")));
        }
        if !self.errors.is_empty() {
            lines.push("Errores:".to_string());
            lines.extend(self.errors.iter().map(|e| format!("  - {e}")));
        }
        lines.join("\n")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ImportRecord {
    pub id: i64,
    pub component_key: String,
    pub mpn: String,
    pub manufacturer: String,
    pub project_dir: String,
    pub imported_at: String,
    pub provider: String,
    pub lifecycle: LifecycleStatus,
    pub report: ImportReport,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProjectSummary {
    pub path: String,
    pub name: String,
    pub last_opened_at: String,
}

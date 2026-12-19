use chrono::Utc;

use crate::models::LifecycleStatus;

pub const ACTIVE_STATUSES: [LifecycleStatus; 3] = [
    LifecycleStatus::Active,
    LifecycleStatus::Preferred,
    LifecycleStatus::New,
];

pub const ADVISED_AGAINST: [LifecycleStatus; 5] = [
    LifecycleStatus::Nrnd,
    LifecycleStatus::LastTimeBuy,
    LifecycleStatus::Eol,
    LifecycleStatus::Obsolete,
    LifecycleStatus::Discontinued,
];

pub fn status_label(status: LifecycleStatus) -> String {
    match status {
        LifecycleStatus::Active => "Activo",
        LifecycleStatus::Preferred => "Recomendado para nuevos diseños",
        LifecycleStatus::New => "Nuevo",
        LifecycleStatus::Nrnd => "NRND (no recomendado para nuevos diseños)",
        LifecycleStatus::LastTimeBuy => "Última compra (LTB)",
        LifecycleStatus::Eol => "Fin de vida (EOL)",
        LifecycleStatus::Obsolete => "Obsoleto",
        LifecycleStatus::Discontinued => "Descatalogado",
        LifecycleStatus::Unknown => "Estado desconocido",
    }
    .to_string()
}

pub fn lifecycle_warning(status: LifecycleStatus) -> String {
    match status {
        LifecycleStatus::Nrnd => "NRND, no recomendado para nuevos diseños.",
        LifecycleStatus::LastTimeBuy => {
            "Componente en última compra (LTB): el stock disponible es limitado."
        }
        LifecycleStatus::Eol => "Componente en fin de vida (EOL).",
        LifecycleStatus::Obsolete => "Componente obsoleto.",
        LifecycleStatus::Discontinued => "Componente descatalogado.",
        LifecycleStatus::Unknown => "Estado comercial desconocido; no se pudo verificar.",
        _ => "",
    }
    .to_string()
}

fn truthy(value: Option<&serde_json::Value>) -> bool {
    match value {
        None | Some(serde_json::Value::Null) => false,
        Some(serde_json::Value::Bool(b)) => *b,
        Some(serde_json::Value::Number(n)) => n.as_i64().map(|v| v != 0).unwrap_or(false),
        Some(serde_json::Value::String(s)) => {
            matches!(
                s.trim().to_lowercase().as_str(),
                "true" | "1" | "yes" | "y" | "si" | "sí"
            )
        }
        _ => false,
    }
}

/// Normaliza el estado comercial del proveedor. El stock nunca se usa como
/// sustituto del estado comercial.
pub fn normalize_lifecycle(
    raw_status: Option<&str>,
    is_discontinued: Option<&serde_json::Value>,
) -> LifecycleStatus {
    if truthy(is_discontinued) {
        return LifecycleStatus::Discontinued;
    }
    let raw = raw_status.unwrap_or("").trim().to_lowercase();
    if raw.is_empty() {
        return LifecycleStatus::Unknown;
    }
    let compact: String = raw
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");

    let has_any = |tokens: &[&str]| tokens.iter().any(|t| compact.contains(t));

    if has_any(&["obsolete", "obsoleted", "obsoleto"]) {
        return LifecycleStatus::Obsolete;
    }
    if has_any(&[
        "discontinued",
        "discontinue",
        "descatalogado",
        "no longer manufactured",
    ]) {
        return LifecycleStatus::Discontinued;
    }
    if has_any(&["end of life", " eol", "eol ", "end-of-life", "fin de vida"]) || compact == "eol" {
        return LifecycleStatus::Eol;
    }
    if has_any(&[
        "last time buy",
        "last time",
        "ltb",
        "ultima compra",
        "última compra",
    ]) {
        return LifecycleStatus::LastTimeBuy;
    }
    if has_any(&[
        "nrnd",
        "not recommended",
        "not for new designs",
        "no recomendado",
    ]) {
        return LifecycleStatus::Nrnd;
    }
    if has_any(&["new product", "new product introduction", "nuevo"]) || compact == "new" {
        return LifecycleStatus::New;
    }
    if has_any(&["preferred", "recommended", "recomendado"]) {
        return LifecycleStatus::Preferred;
    }
    if has_any(&["active", "in production", "activo"]) {
        return LifecycleStatus::Active;
    }
    LifecycleStatus::Unknown
}

pub fn requires_confirmation(status: LifecycleStatus) -> bool {
    ADVISED_AGAINST.contains(&status)
}

pub fn is_default_recommended(status: LifecycleStatus) -> bool {
    ACTIVE_STATUSES.contains(&status)
}

/// Menor es mejor al ordenar por estado comercial.
pub fn lifecycle_rank(status: LifecycleStatus) -> u8 {
    match status {
        LifecycleStatus::Preferred => 0,
        LifecycleStatus::Active => 1,
        LifecycleStatus::New => 2,
        LifecycleStatus::Nrnd => 3,
        LifecycleStatus::LastTimeBuy => 4,
        LifecycleStatus::Eol => 5,
        LifecycleStatus::Obsolete => 6,
        LifecycleStatus::Discontinued => 7,
        LifecycleStatus::Unknown => 8,
    }
}

pub fn verified_now() -> String {
    Utc::now().format("%Y-%m-%dT%H:%M:%S+00:00").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_status_is_unknown_not_active() {
        assert_eq!(normalize_lifecycle(None, None), LifecycleStatus::Unknown);
        assert_eq!(
            normalize_lifecycle(Some(""), Some(&serde_json::Value::Bool(false))),
            LifecycleStatus::Unknown
        );
    }

    #[test]
    fn discontinued_flag_wins() {
        assert_eq!(
            normalize_lifecycle(Some("Active"), Some(&serde_json::Value::Bool(true))),
            LifecycleStatus::Discontinued
        );
    }

    #[test]
    fn recognizes_states_and_spanish_labels() {
        assert_eq!(
            normalize_lifecycle(Some("NRND"), None),
            LifecycleStatus::Nrnd
        );
        assert_eq!(
            normalize_lifecycle(Some("End of Life"), None),
            LifecycleStatus::Eol
        );
        assert_eq!(
            normalize_lifecycle(Some("Last Time Buy"), None),
            LifecycleStatus::LastTimeBuy
        );
        assert_eq!(
            normalize_lifecycle(Some("Preferred"), None),
            LifecycleStatus::Preferred
        );
        assert_eq!(
            status_label(LifecycleStatus::Nrnd),
            "NRND (no recomendado para nuevos diseños)"
        );
    }

    #[test]
    fn confirmation_policy() {
        assert!(requires_confirmation(LifecycleStatus::Nrnd));
        assert!(requires_confirmation(LifecycleStatus::LastTimeBuy));
        assert!(!requires_confirmation(LifecycleStatus::Unknown));
        assert!(is_default_recommended(LifecycleStatus::Preferred));
        assert!(!is_default_recommended(LifecycleStatus::Nrnd));
    }
}

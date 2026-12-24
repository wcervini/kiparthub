//! Búsqueda unificada entre proveedores configurados: Mouser, Component Search
//! Engine, DigiKey (Product Information V4) y proveedores genéricos por URL/JSON.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use kiparthub_core::config::Config;
use kiparthub_core::http::HttpClient;
use kiparthub_core::lifecycle::status_label;
use kiparthub_core::models::LifecycleStatus;
use kiparthub_core::providers::ProviderConfig;
use kiparthub_core::{KiparThubError, Result};
use kiparthub_cse::CseProvider;
use kiparthub_mouser::bom_lookup::unit_price_for_quantity;
use kiparthub_mouser::MouserProvider;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ProviderSearchRequest {
    pub query: String,
    pub provider_id: Option<i64>,
    pub require_datasheet: bool,
    pub require_footprint: bool,
    pub require_3d_model: bool,
    pub require_pinout: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProviderSearchResult {
    pub provider_id: i64,
    pub provider_name: String,
    pub provider_kind: String,
    pub mpn: String,
    pub manufacturer: String,
    pub description: String,
    pub datasheet_url: String,
    pub product_url: String,
    pub sku: String,
    pub price_text: String,
    pub unit_price: Option<f64>,
    pub currency: String,
    pub stock: Option<i64>,
    pub available: bool,
    pub lifecycle: String,
    pub lifecycle_label: String,
    pub has_datasheet: bool,
    pub has_footprint: bool,
    pub has_3d_model: bool,
    pub has_pinout: bool,
    pub source_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProviderSearchResponse {
    pub query: String,
    pub results: Vec<ProviderSearchResult>,
    pub provider_errors: Vec<String>,
}

/// Dependencias que recibe un adaptador al ejecutar el contrato de búsqueda.
/// El transporte HTTP compartido es opcional; sin él, cada proveedor conserva
/// el transporte que ya usa actualmente.
pub struct ProviderSearchContext<'a> {
    pub config: &'a Config,
    pub http: Option<&'a HttpClient>,
}

/// Contrato para convertir la búsqueda de un proveedor en resultados normalizados.
/// `supports` identifica qué `ProviderConfig.kind` puede atender el adaptador;
/// `search` devuelve siempre el mismo DTO independiente del proveedor.
pub trait ProviderSearchAdapter: Send + Sync {
    fn supports(&self, provider_kind: &str) -> bool;

    fn search(
        &self,
        provider: &ProviderConfig,
        query: &str,
        context: &ProviderSearchContext<'_>,
    ) -> Result<Vec<ProviderSearchResult>>;
}

fn mouser_config(provider: &ProviderConfig) -> Config {
    let mut config = Config::load().unwrap_or_default();
    if !provider.api_key.is_empty() {
        config.mouser_api_key = provider.api_key.clone();
    }
    if !provider.username.is_empty() && config.mouser_api_key.is_empty() {
        config.mouser_api_key = provider.username.clone();
    }
    if !provider.email.is_empty() && config.mouser_api_key.is_empty() {
        config.mouser_api_key = provider.email.clone();
    }
    config
}

fn search_mouser(provider: &ProviderConfig, query: &str) -> Result<Vec<ProviderSearchResult>> {
    let config = mouser_config(provider);
    let base_url = if provider.url.trim().is_empty() {
        kiparthub_mouser::MOUSER_BASE_URL
    } else {
        provider.url.trim()
    };
    let client = MouserProvider::new(config).with_base_url(base_url);
    let components = client.search(query, "", "auto", 15)?;
    Ok(components
        .into_iter()
        .map(|component| {
            let price = unit_price_for_quantity(&component, 1);
            let available = component.stock.map(|stock| stock > 0).unwrap_or(false);
            let has_datasheet = component.has_datasheet() && provider.supports_datasheet;
            ProviderSearchResult {
                provider_id: provider.id,
                provider_name: provider.name.clone(),
                provider_kind: provider.kind.clone(),
                mpn: component.mpn.clone(),
                manufacturer: component.manufacturer.clone(),
                description: component.description.clone(),
                datasheet_url: component.datasheet_url.clone(),
                product_url: component.purchase_url.clone(),
                sku: component.provider_part_number.clone(),
                price_text: component.price_summary(),
                unit_price: price.as_ref().map(|(price, _)| *price),
                currency: price
                    .as_ref()
                    .map(|(_, currency)| currency.clone())
                    .unwrap_or_else(|| component.currency.clone()),
                stock: component.stock,
                available,
                lifecycle: component.lifecycle.as_str().to_string(),
                lifecycle_label: status_label(component.lifecycle),
                has_datasheet,
                has_footprint: false && provider.supports_footprint,
                has_3d_model: false && provider.supports_3d,
                has_pinout: false && provider.supports_pinout,
                source_url: if component.source_url.is_empty() {
                    component.purchase_url.clone()
                } else {
                    component.source_url.clone()
                },
            }
        })
        .collect())
}

fn search_cse(provider: &ProviderConfig, query: &str) -> Result<Vec<ProviderSearchResult>> {
    let client = CseProvider::new();
    let parts = client.search_parts(query)?;
    Ok(parts
        .into_iter()
        .map(|part| {
            let has_ecad = !part.ecad_url.is_empty();
            let has_datasheet = !part.datasheet_url.is_empty() && provider.supports_datasheet;
            let has_footprint = has_ecad && provider.supports_footprint;
            let has_3d = part.has_3d_model && provider.supports_3d;
            let has_pinout = (part.pin_count.is_some() || has_ecad) && provider.supports_pinout;
            let available = part.stock.map(|stock| stock > 0).unwrap_or(true);
            ProviderSearchResult {
                provider_id: provider.id,
                provider_name: provider.name.clone(),
                provider_kind: provider.kind.clone(),
                mpn: part.mpn.clone(),
                manufacturer: part.manufacturer.clone(),
                description: part.description.clone(),
                datasheet_url: part.datasheet_url.clone(),
                product_url: part.source_url.clone(),
                sku: part.part_id.clone(),
                price_text: String::new(),
                unit_price: None,
                currency: String::new(),
                stock: part.stock,
                available,
                lifecycle: LifecycleStatus::Unknown.as_str().to_string(),
                lifecycle_label: status_label(LifecycleStatus::Unknown),
                has_datasheet,
                has_footprint,
                has_3d_model: has_3d,
                has_pinout,
                source_url: part.source_url,
            }
        })
        .collect())
}

fn digikey_base_url(provider: &ProviderConfig) -> String {
    let raw = provider.url.trim();
    let base = if raw.is_empty() {
        "https://api.digikey.com"
    } else {
        raw
    };
    base.trim_end_matches('/').to_string()
}

fn digikey_client_id(provider: &ProviderConfig) -> String {
    if !provider.username.trim().is_empty() {
        provider.username.trim().to_string()
    } else {
        provider.email.trim().to_string()
    }
}

fn digikey_client_secret(provider: &ProviderConfig) -> String {
    if !provider.password.is_empty() {
        provider.password.clone()
    } else {
        provider.api_key.clone()
    }
}

fn digikey_text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.trim().to_string(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Bool(flag)) => flag.to_string(),
        _ => String::new(),
    }
}

fn digikey_obj_get<'a>(
    obj: &'a serde_json::Map<String, Value>,
    keys: &[&str],
) -> Option<&'a Value> {
    for key in keys {
        if let Some(value) = obj.get(*key) {
            return Some(value);
        }
    }
    for (key, value) in obj {
        if keys.iter().any(|wanted| key.eq_ignore_ascii_case(wanted)) {
            return Some(value);
        }
    }
    None
}

fn digikey_nested_text(
    obj: &serde_json::Map<String, Value>,
    parent_keys: &[&str],
    child_keys: &[&str],
) -> String {
    match digikey_obj_get(obj, parent_keys) {
        Some(Value::Object(child)) => digikey_text(digikey_obj_get(child, child_keys)),
        other => digikey_text(other),
    }
}

fn digikey_media_entries(product: &serde_json::Map<String, Value>) -> Vec<&Value> {
    let mut entries = Vec::new();
    if let Some(Value::Array(items)) = digikey_obj_get(product, &["Media"]) {
        entries.extend(items.iter());
    }
    if let Some(Value::Array(variations)) = digikey_obj_get(product, &["ProductVariations"]) {
        for variation in variations {
            if let Some(obj) = variation.as_object() {
                if let Some(Value::Array(items)) = digikey_obj_get(obj, &["Media"]) {
                    entries.extend(items.iter());
                }
            }
        }
    }
    entries
}

fn digikey_media_url(entry: &Value) -> String {
    let Some(obj) = entry.as_object() else {
        return String::new();
    };
    digikey_text(digikey_obj_get(
        obj,
        &["Url", "URL", "Link", "MediaUrl", "SmallPhotoUrl"],
    ))
}

fn digikey_media_type(entry: &Value) -> String {
    let Some(obj) = entry.as_object() else {
        return String::new();
    };
    digikey_text(digikey_obj_get(obj, &["MediaType", "Type", "Title"])).to_lowercase()
}

fn digikey_datasheet_url(product: &serde_json::Map<String, Value>) -> String {
    let direct = digikey_text(digikey_obj_get(
        product,
        &[
            "DatasheetUrl",
            "PrimaryDatasheet",
            "Datasheet",
            "DataSheetUrl",
        ],
    ));
    if !direct.is_empty() {
        return direct;
    }
    for entry in digikey_media_entries(product) {
        let kind = digikey_media_type(entry);
        let url = digikey_media_url(entry);
        if !url.is_empty() && kind.contains("datasheet") {
            return url;
        }
    }
    String::new()
}

fn digikey_has_media_kind(product: &serde_json::Map<String, Value>, needles: &[&str]) -> bool {
    digikey_media_entries(product).into_iter().any(|entry| {
        let kind = digikey_media_type(entry);
        needles.iter().any(|needle| kind.contains(needle))
    })
}

fn json_f64_loose(value: Option<&Value>) -> Option<f64> {
    match value {
        Some(Value::Number(number)) => number.as_f64(),
        Some(Value::String(text)) => {
            let cleaned: String = text
                .chars()
                .filter(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-'))
                .collect();
            let normalized = if cleaned.contains(',') && cleaned.contains('.') {
                if cleaned.rfind(',') > cleaned.rfind('.') {
                    cleaned.replace('.', "").replace(',', ".")
                } else {
                    cleaned.replace(',', "")
                }
            } else {
                cleaned.replace(',', ".")
            };
            normalized.parse::<f64>().ok()
        }
        _ => None,
    }
}

fn json_i64_loose(value: Option<&Value>) -> Option<i64> {
    match value {
        Some(Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|value| value as i64)),
        Some(Value::String(text)) => {
            let digits: String = text
                .chars()
                .filter(|c| c.is_ascii_digit() || *c == '-')
                .collect();
            digits.parse::<i64>().ok()
        }
        _ => None,
    }
}

#[derive(Default)]
struct DigiKeyVariation {
    sku: String,
    stock: Option<i64>,
    unit_price: Option<f64>,
    currency: String,
    status: String,
}

fn digikey_variation(variation: &serde_json::Map<String, Value>) -> DigiKeyVariation {
    let sku = digikey_text(digikey_obj_get(
        variation,
        &[
            "DigiKeyProductNumber",
            "DigiKeyPartNumber",
            "SupplierPartNumber",
        ],
    ));
    let stock = json_i64_loose(digikey_obj_get(
        variation,
        &["QuantityAvailable", "Stock", "AvailableQuantity"],
    ));
    let status = match digikey_obj_get(variation, &["ProductStatus"]) {
        Some(Value::Object(status_obj)) => {
            digikey_text(digikey_obj_get(status_obj, &["Status", "StatusText"]))
        }
        other => digikey_text(other),
    };
    let mut unit_price = None;
    let mut currency = String::new();
    if let Some(Value::Array(pricing)) =
        digikey_obj_get(variation, &["StandardPricing", "PriceBreaks", "Pricing"])
    {
        let mut best: Option<(f64, f64)> = None;
        for tier in pricing {
            let Some(obj) = tier.as_object() else {
                continue;
            };
            let break_qty = json_f64_loose(digikey_obj_get(
                obj,
                &["BreakQuantity", "Quantity", "BreakQty"],
            ))
            .unwrap_or(1.0);
            let price = json_f64_loose(digikey_obj_get(obj, &["UnitPrice", "Price", "RawPrice"]));
            if let Some(price) = price {
                let tier_currency =
                    digikey_text(digikey_obj_get(obj, &["Currency", "CurrencyCode"]));
                if currency.is_empty() && !tier_currency.is_empty() {
                    currency = tier_currency;
                }
                if best
                    .map(|(best_qty, best_price)| {
                        // Preferir la escala de cantidad 1 o la más cercana por encima;
                        // si no, el menor precio disponible.
                        (break_qty <= 1.0 && best_qty > 1.0 && price > 0.0)
                            || ((break_qty <= 1.0) == (best_qty <= 1.0) && price < best_price)
                    })
                    .unwrap_or(true)
                {
                    best = Some((break_qty, price));
                }
            }
        }
        unit_price = best.map(|(_, price)| price);
    }
    if unit_price.is_none() {
        unit_price = json_f64_loose(digikey_obj_get(variation, &["UnitPrice", "Price"]));
    }
    if currency.is_empty() {
        currency = digikey_text(digikey_obj_get(variation, &["Currency"]));
    }
    DigiKeyVariation {
        sku,
        stock,
        unit_price,
        currency,
        status,
    }
}

fn map_digikey_product(
    provider: &ProviderConfig,
    product: &serde_json::Map<String, Value>,
) -> Option<ProviderSearchResult> {
    let mpn = digikey_text(digikey_obj_get(
        product,
        &["ManufacturerProductNumber", "ManufacturerPartNumber", "MPN"],
    ));
    if mpn.is_empty() {
        return None;
    }
    let manufacturer = digikey_nested_text(
        product,
        &["Manufacturer", "ManufacturerName"],
        &["Name", "ManufacturerName"],
    );
    let description = digikey_nested_text(
        product,
        &["Description"],
        &["ProductDescription", "DetailedDescription"],
    );
    let datasheet_url = digikey_datasheet_url(product);
    let product_url = digikey_text(digikey_obj_get(
        product,
        &["ProductUrl", "ProductDetailUrl", "Url"],
    ));
    let product_status = match digikey_obj_get(product, &["ProductStatus"]) {
        Some(Value::Object(status_obj)) => {
            digikey_text(digikey_obj_get(status_obj, &["Status", "StatusText"]))
        }
        other => digikey_text(other),
    };
    let mut best: Option<DigiKeyVariation> = None;
    let mut variations = Vec::new();
    if let Some(Value::Array(items)) = digikey_obj_get(product, &["ProductVariations"]) {
        for item in items {
            if let Some(obj) = item.as_object() {
                variations.push(digikey_variation(obj));
            }
        }
    }
    for variation in variations {
        let better = best
            .as_ref()
            .map(|current| {
                let score = |candidate: &DigiKeyVariation| {
                    (candidate.unit_price.is_some() as i32) * 4
                        + (candidate.unit_price.is_some() && candidate.stock.unwrap_or(0) > 0)
                            as i32
                            * 2
                        + (candidate.status.to_lowercase().contains("active")) as i32
                        + (!candidate.sku.is_empty()) as i32
                };
                score(&variation) > score(current)
            })
            .unwrap_or(true);
        if better {
            best = Some(variation);
        }
    }
    let variation = best.unwrap_or_default();
    let status = if !variation.status.is_empty() {
        variation.status
    } else {
        product_status
    };
    let lifecycle = normalize_lifecycle_public(&status);
    let unit_price = variation.unit_price;
    let currency = if !variation.currency.is_empty() {
        variation.currency
    } else if unit_price.is_some() {
        "EUR".to_string()
    } else {
        String::new()
    };
    let stock = variation.stock;
    let available = stock.map(|value| value > 0).unwrap_or_else(|| {
        !matches!(
            lifecycle,
            LifecycleStatus::Obsolete | LifecycleStatus::Discontinued
        )
    });
    let price_text = unit_price
        .map(|price| format!("{price} {currency}").trim().to_string())
        .unwrap_or_default();
    let has_datasheet = !datasheet_url.is_empty() && provider.supports_datasheet;
    let has_footprint = digikey_has_media_kind(product, &["footprint", "land pattern", "cad"])
        && provider.supports_footprint;
    let has_3d_model =
        digikey_has_media_kind(product, &["3d", "step", "model"]) && provider.supports_3d;
    let has_pinout =
        digikey_has_media_kind(product, &["pinout", "pin-out"]) && provider.supports_pinout;
    Some(ProviderSearchResult {
        provider_id: provider.id,
        provider_name: provider.name.clone(),
        provider_kind: provider.kind.clone(),
        mpn,
        manufacturer,
        description,
        datasheet_url,
        product_url,
        sku: variation.sku,
        price_text,
        unit_price,
        currency,
        stock,
        available,
        lifecycle: lifecycle.as_str().to_string(),
        lifecycle_label: status_label(lifecycle),
        has_datasheet,
        has_footprint,
        has_3d_model,
        has_pinout,
        source_url: String::new(),
    })
}

fn search_digikey(
    provider: &ProviderConfig,
    query: &str,
    shared_http: Option<&HttpClient>,
    config: &Config,
) -> Result<Vec<ProviderSearchResult>> {
    let client_id = digikey_client_id(provider);
    let client_secret = digikey_client_secret(provider);
    if client_id.is_empty() || client_secret.is_empty() {
        return Err(KiparThubError::Validation(
            "DigiKey necesita Client ID (usuario) y Client Secret (contraseña o API key)."
                .to_string(),
        ));
    }
    let owned_client;
    let client = if let Some(http) = shared_http {
        http
    } else {
        owned_client = HttpClient::new(
            Duration::from_secs(config.request_timeout_seconds.max(1)),
            config.max_download_mb.max(1) * 1024 * 1024,
        );
        &owned_client
    };
    let base = digikey_base_url(provider);
    let form_body = format!(
        "client_id={}&client_secret={}&grant_type=client_credentials",
        url::form_urlencoded::byte_serialize(client_id.as_bytes()).collect::<String>(),
        url::form_urlencoded::byte_serialize(client_secret.as_bytes()).collect::<String>(),
    );
    let mut token_headers = HashMap::new();
    token_headers.insert(
        "Content-Type".to_string(),
        "application/x-www-form-urlencoded".to_string(),
    );
    token_headers.insert("Accept".to_string(), "application/json".to_string());
    let token_url = format!("{base}/v1/oauth2/token");
    let token_response = client.request(
        "POST",
        &token_url,
        token_headers,
        Some(form_body.into_bytes()),
        None,
    )?;
    let token_json = token_response.json()?;
    let access_token = token_json
        .get("access_token")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if access_token.is_empty() {
        return Err(KiparThubError::Validation(
            "DigiKey no devolvió access_token; revisa el Client ID y el Client Secret.".to_string(),
        ));
    }
    let mut headers = HashMap::new();
    headers.insert(
        "Authorization".to_string(),
        format!("Bearer {access_token}"),
    );
    headers.insert("X-DIGIKEY-Client-Id".to_string(), client_id);
    headers.insert("Content-Type".to_string(), "application/json".to_string());
    headers.insert("Accept".to_string(), "application/json".to_string());
    headers.insert("X-DIGIKEY-Locale-Site".to_string(), "ES".to_string());
    headers.insert("X-DIGIKEY-Locale-Language".to_string(), "es".to_string());
    headers.insert("X-DIGIKEY-Locale-Currency".to_string(), "EUR".to_string());
    let payload = serde_json::json!({
        "Keywords": query,
        "Limit": 15,
        "Offset": 0,
    });
    let body = serde_json::to_vec(&payload).map_err(|e| {
        KiparThubError::Validation(format!("No se pudo preparar la búsqueda DigiKey: {e}"))
    })?;
    let search_url = format!("{base}/products/v4/search/keyword");
    let response = client.request("POST", &search_url, headers, Some(body), None)?;
    let data = response.json()?;
    let products = data
        .get("Products")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut results = Vec::new();
    for product in &products {
        if let Some(obj) = product.as_object() {
            if let Some(result) = map_digikey_product(provider, obj) {
                results.push(result);
            }
        }
    }
    Ok(results)
}

fn value_string(obj: &serde_json::Map<String, Value>, keys: &[&str]) -> String {
    let mut lower = HashMap::new();
    for (k, v) in obj {
        lower.insert(k.to_lowercase(), v);
    }
    for key in keys {
        if let Some(value) = lower.get(&key.to_lowercase()) {
            match value {
                Value::String(s) => return s.trim().to_string(),
                Value::Number(n) => return n.to_string(),
                Value::Bool(b) => return b.to_string(),
                Value::Null => {}
                other => return other.to_string(),
            }
        }
    }
    String::new()
}

fn value_i64(obj: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<i64> {
    let text = value_string(obj, keys);
    if text.is_empty() {
        return None;
    }
    text.parse::<i64>().ok().or_else(|| {
        let digits: String = text
            .chars()
            .filter(|c| c.is_ascii_digit() || *c == '-')
            .collect();
        digits.parse::<i64>().ok()
    })
}

fn value_f64(obj: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<f64> {
    let text = value_string(obj, keys);
    if text.is_empty() {
        return None;
    }
    let cleaned: String = text
        .chars()
        .filter(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-'))
        .collect();
    if cleaned.is_empty() {
        return None;
    }
    let normalized = if cleaned.contains(',') && cleaned.contains('.') {
        if cleaned.rfind(',') > cleaned.rfind('.') {
            cleaned.replace('.', "").replace(',', ".")
        } else {
            cleaned.replace(',', "")
        }
    } else if cleaned.contains(',') {
        cleaned.replace(',', ".")
    } else {
        cleaned
    };
    normalized.parse::<f64>().ok()
}

fn value_bool(obj: &serde_json::Map<String, Value>, keys: &[&str]) -> Option<bool> {
    let text = value_string(obj, keys).to_lowercase();
    if text.is_empty() {
        return None;
    }
    Some(matches!(
        text.as_str(),
        "true" | "1" | "yes" | "y" | "si" | "sí" | "available" | "disponible"
    ))
}

fn generic_array(value: &Value) -> Vec<&serde_json::Map<String, Value>> {
    let candidates: Vec<&Value> = match value {
        Value::Array(items) => items.iter().collect(),
        Value::Object(obj) => {
            let mut found = Vec::new();
            for key in [
                "results",
                "parts",
                "items",
                "data",
                "components",
                "products",
            ] {
                if let Some(Value::Array(items)) = obj
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(key))
                    .map(|(_, v)| v)
                {
                    found.extend(items.iter());
                }
            }
            if found.is_empty() {
                return Vec::new();
            }
            found
        }
        _ => return Vec::new(),
    };
    candidates
        .into_iter()
        .filter_map(Value::as_object)
        .collect()
}

fn parse_generic_value(obj: &serde_json::Map<String, Value>) -> Option<ProviderSearchResult> {
    let mpn = value_string(
        obj,
        &[
            "mpn",
            "manufacturer_part_number",
            "ManufacturerPartNumber",
            "part_number",
            "PartNo",
            "value",
            "name",
        ],
    );
    if mpn.is_empty() {
        return None;
    }
    let datasheet_url = value_string(
        obj,
        &[
            "datasheet_url",
            "datasheet",
            "DataSheetUrl",
            "datasheet_link",
        ],
    );
    let product_url = value_string(
        obj,
        &[
            "product_url",
            "url",
            "link",
            "ProductDetailUrl",
            "product_detail_url",
        ],
    );
    let sku = value_string(
        obj,
        &[
            "sku",
            "supplier_sku",
            "supplier_part_number",
            "MouserPartNumber",
            "part_id",
            "PartID",
            "id",
        ],
    );
    let stock = value_i64(
        obj,
        &["stock", "AvailabilityInStock", "availability", "quantity"],
    );
    let available = value_bool(obj, &["available", "in_stock", "disponible"])
        .unwrap_or_else(|| stock.map(|value| value > 0).unwrap_or(false));
    let has_footprint = value_bool(
        obj,
        &["has_footprint", "footprint_available", "has_footprints"],
    )
    .unwrap_or(false);
    let has_3d = value_bool(
        obj,
        &["has_3d_model", "has_3d", "has3d", "model_3d_available"],
    )
    .unwrap_or(false);
    let has_pinout =
        value_bool(obj, &["has_pinout", "pinout_available", "pinout"]).unwrap_or(false);
    let has_datasheet = value_bool(obj, &["has_datasheet", "datasheet_available"])
        .unwrap_or(!datasheet_url.is_empty());
    let lifecycle_raw = value_string(obj, &["lifecycle", "lifecycle_status", "status"]);
    let lifecycle = normalize_lifecycle_public(&lifecycle_raw);
    let price = value_f64(obj, &["unit_price", "price", "raw_price"]);
    let price_text = value_string(obj, &["price_text", "price"]);
    Some(ProviderSearchResult {
        provider_id: 0,
        provider_name: String::new(),
        provider_kind: "generic".to_string(),
        mpn,
        manufacturer: value_string(obj, &["manufacturer", "Manuf", "mfr", "brand"]),
        description: value_string(obj, &["description", "Desc", "summary"]),
        datasheet_url,
        product_url,
        sku,
        price_text,
        unit_price: price,
        currency: value_string(obj, &["currency"]),
        stock,
        available,
        lifecycle: lifecycle.as_str().to_string(),
        lifecycle_label: status_label(lifecycle),
        has_datasheet,
        has_footprint,
        has_3d_model: has_3d,
        has_pinout,
        source_url: value_string(obj, &["source_url", "url"]),
    })
}

fn normalize_lifecycle_public(raw: &str) -> LifecycleStatus {
    kiparthub_core::lifecycle::normalize_lifecycle(Some(raw), None)
}

fn farnell_base_url(provider: &ProviderConfig) -> String {
    let raw = provider.url.trim();
    let base = if raw.is_empty() {
        "https://api.element14.com"
    } else {
        raw
    };
    let base = base.trim_end_matches('/');
    if base.ends_with("/catalog/products") {
        base.to_string()
    } else {
        format!("{base}/catalog/products")
    }
}

fn farnell_api_key(provider: &ProviderConfig) -> String {
    if !provider.api_key.trim().is_empty() {
        provider.api_key.trim().to_string()
    } else if !provider.password.is_empty() {
        provider.password.clone()
    } else {
        String::new()
    }
}

fn farnell_store(provider: &ProviderConfig) -> String {
    let store = provider.username.trim();
    if store.is_empty() {
        "es.farnell.com".to_string()
    } else {
        store.to_string()
    }
}

fn farnell_currency(store: &str) -> &'static str {
    let store = store.to_lowercase();
    if store.starts_with("uk.") || store.starts_with("cpc") {
        "GBP"
    } else if store.starts_with("canada.newark.com") {
        "CAD"
    } else if store.starts_with("mexico.newark.com") {
        "MXN"
    } else if store.starts_with("www.newark.com") {
        "USD"
    } else if store.starts_with("ch.") {
        "CHF"
    } else if store.starts_with("pl.") {
        "PLN"
    } else if store.starts_with("cz.") {
        "CZK"
    } else if store.starts_with("dk.") {
        "DKK"
    } else if store.starts_with("se.") {
        "SEK"
    } else if store.starts_with("no.") {
        "NOK"
    } else if store.starts_with("hu.") {
        "HUF"
    } else if store.starts_with("ro.") {
        "RON"
    } else if store.starts_with("bg.") {
        "BGN"
    } else if store.starts_with("tr.") {
        "TRY"
    } else if store.starts_with("il.") {
        "ILS"
    } else if store.starts_with("ru.") {
        "RUB"
    } else if store.starts_with("au.") {
        "AUD"
    } else if store.starts_with("nz.") {
        "NZD"
    } else if store.starts_with("sg.") {
        "SGD"
    } else if store.starts_with("hk.") {
        "HKD"
    } else if store.starts_with("my.") {
        "MYR"
    } else if store.starts_with("ph.") {
        "PHP"
    } else if store.starts_with("th.") {
        "THB"
    } else if store.starts_with("in.") {
        "INR"
    } else if store.starts_with("tw.") {
        "TWD"
    } else if store.starts_with("kr.") {
        "KRW"
    } else if store.starts_with("vn.") {
        "VND"
    } else if store.starts_with("cn.") {
        "CNY"
    } else {
        "EUR"
    }
}

fn farnell_unit_price(product: &serde_json::Map<String, Value>) -> Option<f64> {
    let prices = product.get("prices")?.as_array()?;
    let mut best: Option<(f64, f64)> = None;
    for tier in prices {
        let Some(obj) = tier.as_object() else {
            continue;
        };
        let from = value_f64(obj, &["from"]).unwrap_or(1.0);
        let Some(cost) = value_f64(obj, &["cost", "price", "unitPrice"]) else {
            continue;
        };
        if cost <= 0.0 {
            continue;
        }
        let better = match best {
            None => true,
            Some((best_from, best_cost)) => {
                (from <= 1.0 && best_from > 1.0)
                    || ((from <= 1.0) == (best_from <= 1.0)
                        && (from < best_from || (from == best_from && cost < best_cost)))
            }
        };
        if better {
            best = Some((from, cost));
        }
    }
    best.map(|(_, cost)| cost)
}

fn farnell_lifecycle(product: &serde_json::Map<String, Value>) -> (LifecycleStatus, String) {
    let release = value_i64(product, &["releaseStatusCode"]);
    let status_text = value_string(
        product,
        &["productStatus", "lifecycleStatus", "lifecycle", "status"],
    );
    let lifecycle = match release {
        Some(7) => LifecycleStatus::Discontinued,
        Some(6) => LifecycleStatus::Nrnd,
        Some(1) | Some(2) | Some(4) => LifecycleStatus::Active,
        _ => normalize_lifecycle_public(&status_text),
    };
    let raw = if !status_text.is_empty() {
        status_text
    } else if let Some(code) = release {
        code.to_string()
    } else {
        String::new()
    };
    (lifecycle, raw)
}

fn farnell_datasheet_url(product: &serde_json::Map<String, Value>) -> String {
    if let Some(Value::Array(items)) = product.get("datasheets") {
        for item in items {
            let Some(obj) = item.as_object() else {
                continue;
            };
            let url = value_string(obj, &["url", "datasheetUrl", "link"]);
            if !url.is_empty() {
                return url;
            }
        }
    }
    value_string(product, &["datasheetUrl", "datasheetURL", "datasheet"])
}

fn search_farnell(
    provider: &ProviderConfig,
    query: &str,
    shared_http: Option<&HttpClient>,
    config: &Config,
) -> Result<Vec<ProviderSearchResult>> {
    let api_key = farnell_api_key(provider);
    if api_key.is_empty() {
        return Err(KiparThubError::Validation(
            "Farnell necesita la API Key de Element14 (campo API Key o Contraseña).".to_string(),
        ));
    }
    let store = farnell_store(provider);
    let endpoint = farnell_base_url(provider);
    let term = format!("any:{query}");
    let query_string = url::form_urlencoded::Serializer::new(String::new())
        .extend_pairs([
            ("versionNumber", "1.5"),
            ("term", term.as_str()),
            ("storeInfo.id", store.as_str()),
            ("resultsSettings.offset", "0"),
            ("resultsSettings.numberOfResults", "15"),
            ("resultsSettings.refinements.filters", ""),
            ("resultsSettings.responseGroup", "large"),
            ("callInfo.responseDataFormat", "JSON"),
            ("callInfo.apiKey", api_key.as_str()),
        ])
        .finish();
    let url = format!("{endpoint}?{query_string}");
    let mut headers = HashMap::new();
    headers.insert("Accept".to_string(), "application/json".to_string());
    let owned_client;
    let client = if let Some(http) = shared_http {
        http
    } else {
        owned_client = HttpClient::new(
            Duration::from_secs(config.request_timeout_seconds.max(1)),
            config.max_download_mb.max(1) * 1024 * 1024,
        );
        &owned_client
    };
    let response = match client.request("GET", &url, headers, None, None) {
        Ok(response) => response,
        Err(KiparThubError::Network {
            status: Some(401 | 403),
            ..
        }) => {
            return Err(KiparThubError::provider(
                "Farnell rechazó la API Key (HTTP 401/403). Revisa la API Key en Proveedores.",
            ))
        }
        Err(error) => return Err(error),
    };
    let data = response.json()?;
    if let Some(error) = data
        .get("error")
        .or_else(|| data.get("errorMessage"))
        .or_else(|| data.get("fault"))
    {
        return Err(KiparThubError::provider(format!(
            "Farnell devolvió un error: {}",
            error.to_string().chars().take(300).collect::<String>()
        )));
    }
    let products = data
        .get("keywordSearchReturn")
        .and_then(|value| value.get("products"))
        .and_then(Value::as_array)
        .or_else(|| data.get("products").and_then(Value::as_array))
        .cloned()
        .unwrap_or_default();
    let currency = farnell_currency(&store);
    let mut results = Vec::new();
    for product in &products {
        let Some(obj) = product.as_object() else {
            continue;
        };
        let mpn = value_string(
            obj,
            &[
                "translatedManufacturerPartNumber",
                "manufacturerPartNumber",
                "mpn",
            ],
        );
        if mpn.is_empty() {
            continue;
        }
        let manufacturer = value_string(obj, &["brandName", "vendorName", "manufacturer", "brand"]);
        let overview_description = obj
            .get("productOverview")
            .and_then(Value::as_object)
            .map(|overview| value_string(overview, &["description"]))
            .unwrap_or_default();
        let description = if !overview_description.is_empty() {
            overview_description
        } else {
            value_string(obj, &["displayName", "description"])
        };
        let datasheet_url = farnell_datasheet_url(obj);
        let product_url = value_string(obj, &["productURL", "productUrl", "url"]);
        let sku = value_string(obj, &["sku", "productNumber"]);
        let stock = value_i64(obj, &["inv", "quantityAvailable"]).or_else(|| {
            obj.get("stock")
                .and_then(Value::as_object)
                .and_then(|stock| value_i64(stock, &["level", "inv"]))
        });
        let available = stock.map(|value| value > 0).unwrap_or(false);
        let unit_price = farnell_unit_price(obj);
        let price_text = unit_price
            .map(|price| format!("{price} {currency}"))
            .unwrap_or_default();
        let (lifecycle, _lifecycle_raw) = farnell_lifecycle(obj);
        let has_datasheet = !datasheet_url.is_empty() && provider.supports_datasheet;
        results.push(ProviderSearchResult {
            provider_id: provider.id,
            provider_name: provider.name.clone(),
            provider_kind: provider.kind.clone(),
            mpn,
            manufacturer,
            description,
            datasheet_url,
            product_url: product_url.clone(),
            sku,
            price_text,
            unit_price,
            currency: currency.to_string(),
            stock,
            available,
            lifecycle: lifecycle.as_str().to_string(),
            lifecycle_label: status_label(lifecycle),
            has_datasheet,
            has_footprint: false,
            has_3d_model: false,
            has_pinout: false,
            source_url: product_url,
        });
    }
    Ok(results)
}

fn search_generic(
    provider: &ProviderConfig,
    query: &str,
    http: Option<&HttpClient>,
    config: &Config,
) -> Result<Vec<ProviderSearchResult>> {
    if provider.url.trim().is_empty() {
        return Err(KiparThubError::Validation(
            "El proveedor genérico no tiene URL de búsqueda.".to_string(),
        ));
    }
    let encoded_query: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
    let encoded_api_key: String =
        url::form_urlencoded::byte_serialize(provider.api_key.as_bytes()).collect();
    let encoded_username: String =
        url::form_urlencoded::byte_serialize(provider.username.as_bytes()).collect();
    let encoded_email: String =
        url::form_urlencoded::byte_serialize(provider.email.as_bytes()).collect();
    let had_query_placeholder = provider.url.contains("{query}");
    let mut url = provider
        .url
        .replace("{query}", &encoded_query)
        .replace("{api_key}", &encoded_api_key)
        .replace("{username}", &encoded_username)
        .replace("{email}", &encoded_email);
    if !had_query_placeholder && !url.contains("q=") {
        let separator = if url.contains('?') { '&' } else { '?' };
        url = format!("{url}{separator}q={encoded_query}");
    }
    let mut headers = HashMap::new();
    headers.insert("Accept".to_string(), "application/json".to_string());
    if !provider.api_key.is_empty() && !provider.url.contains("{api_key}") {
        headers.insert("X-API-Key".to_string(), provider.api_key.clone());
    }
    if !provider.username.is_empty() || !provider.password.is_empty() {
        let token = base64::engine::general_purpose::STANDARD
            .encode(format!("{}:{}", provider.username, provider.password));
        headers.insert("Authorization".to_string(), format!("Basic {token}"));
    }
    let owned_client;
    let client = if let Some(http) = http {
        http
    } else {
        owned_client = HttpClient::new(
            Duration::from_secs(config.request_timeout_seconds.max(1)),
            config.max_download_mb.max(1) * 1024 * 1024,
        );
        &owned_client
    };
    let response = client.request("GET", &url, headers, None, None)?;
    let data = response.json()?;
    let mut results = Vec::new();
    for obj in generic_array(&data) {
        if let Some(mut result) = parse_generic_value(obj) {
            result.provider_id = provider.id;
            result.provider_name = provider.name.clone();
            result.provider_kind = provider.kind.clone();
            result.has_datasheet = result.has_datasheet && provider.supports_datasheet;
            result.has_footprint = result.has_footprint && provider.supports_footprint;
            result.has_3d_model = result.has_3d_model && provider.supports_3d;
            result.has_pinout = result.has_pinout && provider.supports_pinout;
            if result.source_url.is_empty() {
                result.source_url = result.product_url.clone();
            }
            results.push(result);
        }
    }
    Ok(results)
}

/// Adaptador de Mouser al contrato normalizado de búsqueda.
pub struct MouserSearchAdapter;

impl ProviderSearchAdapter for MouserSearchAdapter {
    fn supports(&self, provider_kind: &str) -> bool {
        provider_kind == "mouser"
    }

    fn search(
        &self,
        provider: &ProviderConfig,
        query: &str,
        context: &ProviderSearchContext<'_>,
    ) -> Result<Vec<ProviderSearchResult>> {
        let Some(http) = context.http else {
            return search_mouser(provider, query);
        };
        let config = mouser_config(provider);
        let base_url = if provider.url.trim().is_empty() {
            kiparthub_mouser::MOUSER_BASE_URL
        } else {
            provider.url.trim()
        };
        MouserProvider::new(config)
            .with_base_url(base_url)
            .with_http(http.clone())
            .search(query, "", "auto", 15)
            .map(map_mouser_components)
    }
}

/// Adaptador de CSE/SamacSys al contrato normalizado de búsqueda.
pub struct CseSearchAdapter;

impl ProviderSearchAdapter for CseSearchAdapter {
    fn supports(&self, provider_kind: &str) -> bool {
        provider_kind == "cse"
    }

    fn search(
        &self,
        provider: &ProviderConfig,
        query: &str,
        context: &ProviderSearchContext<'_>,
    ) -> Result<Vec<ProviderSearchResult>> {
        let Some(http) = context.http else {
            return search_cse(provider, query);
        };
        CseProvider::new()
            .with_http(http.clone())
            .search_parts(query)
            .map(|parts| {
                let mut results = search_cse_from_parts(provider, parts);
                results.sort_by(|a, b| a.mpn.cmp(&b.mpn));
                results
            })
    }
}

/// Adaptador de DigiKey al contrato normalizado de búsqueda.
pub struct DigiKeySearchAdapter;

impl ProviderSearchAdapter for DigiKeySearchAdapter {
    fn supports(&self, provider_kind: &str) -> bool {
        provider_kind == "digikey"
    }

    fn search(
        &self,
        provider: &ProviderConfig,
        query: &str,
        context: &ProviderSearchContext<'_>,
    ) -> Result<Vec<ProviderSearchResult>> {
        search_digikey(provider, query, context.http, context.config)
    }
}

/// Adaptador de Farnell/Element14 al contrato normalizado de búsqueda.
pub struct FarnellSearchAdapter;

impl ProviderSearchAdapter for FarnellSearchAdapter {
    fn supports(&self, provider_kind: &str) -> bool {
        provider_kind == "farnell"
    }

    fn search(
        &self,
        provider: &ProviderConfig,
        query: &str,
        context: &ProviderSearchContext<'_>,
    ) -> Result<Vec<ProviderSearchResult>> {
        search_farnell(provider, query, context.http, context.config)
    }
}

/// Adaptador de respaldo para proveedores genéricos configurados por URL/JSON.
pub struct GenericSearchAdapter;

impl ProviderSearchAdapter for GenericSearchAdapter {
    fn supports(&self, _provider_kind: &str) -> bool {
        true
    }

    fn search(
        &self,
        provider: &ProviderConfig,
        query: &str,
        context: &ProviderSearchContext<'_>,
    ) -> Result<Vec<ProviderSearchResult>> {
        search_generic(provider, query, context.http, context.config)
    }
}

fn matches_filters(result: &ProviderSearchResult, request: &ProviderSearchRequest) -> bool {
    (!request.require_datasheet || result.has_datasheet)
        && (!request.require_footprint || result.has_footprint)
        && (!request.require_3d_model || result.has_3d_model)
        && (!request.require_pinout || result.has_pinout)
}

/// Ejecuta la búsqueda en el proveedor seleccionado o en todos los habilitados.
pub fn search_providers(
    providers: &[ProviderConfig],
    request: &ProviderSearchRequest,
) -> ProviderSearchResponse {
    search_providers_with_http(providers, request, None)
}

/// Variante testeable que permite inyectar un `HttpClient` simulado.
pub fn search_providers_with_http(
    providers: &[ProviderConfig],
    request: &ProviderSearchRequest,
    shared_http: Option<Arc<HttpClient>>,
) -> ProviderSearchResponse {
    let config = Config::load().unwrap_or_default();
    let adapters: [&dyn ProviderSearchAdapter; 5] = [
        &MouserSearchAdapter,
        &CseSearchAdapter,
        &DigiKeySearchAdapter,
        &FarnellSearchAdapter,
        &GenericSearchAdapter,
    ];
    search_providers_with_adapters(
        providers,
        request,
        &adapters,
        shared_http.as_deref(),
        &config,
    )
}

/// Ejecuta los adaptadores registrados y normaliza sus resultados.
/// El primer adaptador cuyo `supports` acepte el tipo del proveedor lo atiende;
/// incluye `GenericSearchAdapter` al final para conservar el respaldo por URL/JSON.
pub fn search_providers_with_adapters(
    providers: &[ProviderConfig],
    request: &ProviderSearchRequest,
    adapters: &[&dyn ProviderSearchAdapter],
    shared_http: Option<&HttpClient>,
    config: &Config,
) -> ProviderSearchResponse {
    let query = request.query.trim().to_string();
    let mut response = ProviderSearchResponse {
        query: query.clone(),
        results: Vec::new(),
        provider_errors: Vec::new(),
    };
    if query.len() < 2 {
        response
            .provider_errors
            .push("Introduce al menos 2 caracteres para buscar.".to_string());
        return response;
    }
    let context = ProviderSearchContext {
        config,
        http: shared_http,
    };
    for provider in providers {
        if !provider.enabled {
            continue;
        }
        if let Some(selected) = request.provider_id {
            if provider.id != selected {
                continue;
            }
        }
        let results = match adapters
            .iter()
            .find(|adapter| adapter.supports(&provider.kind))
        {
            Some(adapter) => adapter.search(provider, &query, &context),
            None => Err(KiparThubError::Validation(format!(
                "No hay adaptador de búsqueda para el proveedor {}.",
                provider.kind
            ))),
        };
        match results {
            Ok(mut items) => {
                for item in &mut items {
                    if item.provider_name.is_empty() {
                        item.provider_id = provider.id;
                        item.provider_name = provider.name.clone();
                        item.provider_kind = provider.kind.clone();
                        item.has_datasheet &= provider.supports_datasheet;
                        item.has_footprint &= provider.supports_footprint;
                        item.has_3d_model &= provider.supports_3d;
                        item.has_pinout &= provider.supports_pinout;
                    }
                }
                items.retain(|item| matches_filters(item, request));
                response.results.extend(items);
            }
            Err(err) => {
                response
                    .provider_errors
                    .push(format!("{}: {err}", provider.name));
            }
        }
    }
    response.results.sort_by(|a, b| {
        a.mpn
            .to_lowercase()
            .cmp(&b.mpn.to_lowercase())
            .then_with(|| b.available.cmp(&a.available))
            .then_with(|| a.provider_name.cmp(&b.provider_name))
    });
    response
}

fn map_mouser_components(
    components: Vec<kiparthub_core::models::Component>,
) -> Vec<ProviderSearchResult> {
    components
        .into_iter()
        .map(|component| {
            let price = unit_price_for_quantity(&component, 1);
            let available = component.stock.map(|stock| stock > 0).unwrap_or(false);
            ProviderSearchResult {
                provider_id: 0,
                provider_name: String::new(),
                provider_kind: "mouser".to_string(),
                mpn: component.mpn.clone(),
                manufacturer: component.manufacturer.clone(),
                description: component.description.clone(),
                datasheet_url: component.datasheet_url.clone(),
                product_url: component.purchase_url.clone(),
                sku: component.provider_part_number.clone(),
                price_text: component.price_summary(),
                unit_price: price.as_ref().map(|(price, _)| *price),
                currency: price
                    .as_ref()
                    .map(|(_, currency)| currency.clone())
                    .unwrap_or_else(|| component.currency.clone()),
                stock: component.stock,
                available,
                lifecycle: component.lifecycle.as_str().to_string(),
                lifecycle_label: status_label(component.lifecycle),
                has_datasheet: component.has_datasheet(),
                has_footprint: false,
                has_3d_model: false,
                has_pinout: false,
                source_url: if component.source_url.is_empty() {
                    component.purchase_url.clone()
                } else {
                    component.source_url.clone()
                },
            }
        })
        .collect()
}

fn search_cse_from_parts(
    provider: &ProviderConfig,
    parts: Vec<kiparthub_cse::CsePart>,
) -> Vec<ProviderSearchResult> {
    parts
        .into_iter()
        .map(|part| {
            let has_ecad = !part.ecad_url.is_empty();
            let has_datasheet = !part.datasheet_url.is_empty() && provider.supports_datasheet;
            let has_footprint = has_ecad && provider.supports_footprint;
            let has_3d = part.has_3d_model && provider.supports_3d;
            let has_pinout = (part.pin_count.is_some() || has_ecad) && provider.supports_pinout;
            let available = part.stock.map(|stock| stock > 0).unwrap_or(true);
            ProviderSearchResult {
                provider_id: provider.id,
                provider_name: provider.name.clone(),
                provider_kind: provider.kind.clone(),
                mpn: part.mpn.clone(),
                manufacturer: part.manufacturer.clone(),
                description: part.description.clone(),
                datasheet_url: part.datasheet_url.clone(),
                product_url: part.source_url.clone(),
                sku: part.part_id.clone(),
                price_text: String::new(),
                unit_price: None,
                currency: String::new(),
                stock: part.stock,
                available,
                lifecycle: LifecycleStatus::Unknown.as_str().to_string(),
                lifecycle_label: status_label(LifecycleStatus::Unknown),
                has_datasheet,
                has_footprint,
                has_3d_model: has_3d,
                has_pinout,
                source_url: part.source_url,
            }
        })
        .collect()
}

#[allow(dead_code)]
fn _keep_cse_helpers() {
    let _ = search_cse;
    let _ = search_mouser;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, VecDeque};
    use std::sync::Mutex;

    use kiparthub_core::http::{HttpRequest, HttpResponse, HttpTransport};
    use kiparthub_core::providers::ProviderConfig;

    struct MockTransport {
        responses: Mutex<VecDeque<Result<HttpResponse>>>,
        requests: Mutex<Vec<HttpRequest>>,
    }

    impl MockTransport {
        fn new(responses: Vec<Result<HttpResponse>>) -> Arc<Self> {
            Arc::new(Self {
                responses: Mutex::new(responses.into()),
                requests: Mutex::new(Vec::new()),
            })
        }
        fn requests(&self) -> Vec<HttpRequest> {
            self.requests.lock().unwrap().clone()
        }
    }

    impl HttpTransport for MockTransport {
        fn request(&self, req: &HttpRequest) -> Result<HttpResponse> {
            self.requests.lock().unwrap().push(req.clone());
            let mut responses = self.responses.lock().unwrap();
            responses.pop_front().unwrap_or_else(|| {
                Err(KiparThubError::network(
                    "sin respuesta simulada",
                    None,
                    None,
                ))
            })
        }
    }

    struct FixtureAdapter;

    impl ProviderSearchAdapter for FixtureAdapter {
        fn supports(&self, provider_kind: &str) -> bool {
            provider_kind == "fixture"
        }

        fn search(
            &self,
            _provider: &ProviderConfig,
            query: &str,
            context: &ProviderSearchContext<'_>,
        ) -> Result<Vec<ProviderSearchResult>> {
            assert_eq!(context.config.max_download_mb, 80);
            assert!(context.http.is_none());
            Ok(vec![ProviderSearchResult {
                mpn: query.to_string(),
                has_datasheet: true,
                ..Default::default()
            }])
        }
    }

    fn json_response(value: Value) -> Result<HttpResponse> {
        Ok(HttpResponse {
            status: 200,
            headers: HashMap::from([("content-type".to_string(), "application/json".to_string())]),
            body: serde_json::to_vec(&value).unwrap(),
            url: "https://example.test/api".to_string(),
        })
    }

    fn generic_provider(id: i64, name: &str) -> ProviderConfig {
        ProviderConfig {
            id,
            name: name.to_string(),
            kind: "generic".to_string(),
            url: "https://api.example.test/search?q={query}&key={api_key}".to_string(),
            username: "user".to_string(),
            email: "user@example.com".to_string(),
            password: "pass".to_string(),
            api_key: "APIKEY".to_string(),
            enabled: true,
            supports_datasheet: true,
            supports_footprint: true,
            supports_3d: true,
            supports_pinout: true,
        }
    }

    #[test]
    fn custom_adapter_uses_injected_contract_and_normalized_result() {
        let provider = ProviderConfig {
            id: 42,
            name: "Proveedor de prueba".to_string(),
            kind: "fixture".to_string(),
            supports_datasheet: true,
            ..Default::default()
        };
        let request = ProviderSearchRequest {
            query: "  AB123  ".to_string(),
            ..Default::default()
        };
        let config = Config::default();
        let adapter = FixtureAdapter;
        let response =
            search_providers_with_adapters(&[provider], &request, &[&adapter], None, &config);

        assert_eq!(response.query, "AB123");
        assert!(response.provider_errors.is_empty());
        assert_eq!(response.results.len(), 1);
        assert_eq!(response.results[0].mpn, "AB123");
        assert_eq!(response.results[0].provider_id, 42);
        assert_eq!(response.results[0].provider_name, "Proveedor de prueba");
        assert_eq!(response.results[0].provider_kind, "fixture");
        assert!(response.results[0].has_datasheet);
    }

    #[test]
    fn generic_provider_search_maps_results_auth_and_filters() {
        let transport = MockTransport::new(vec![json_response(serde_json::json!({
            "results": [
                {
                    "mpn": "NE555P",
                    "manufacturer": "Texas Instruments",
                    "description": "Temporizador",
                    "datasheet_url": "https://example.test/ne555.pdf",
                    "product_url": "https://shop.example/ne555p",
                    "sku": "SKU-1",
                    "price": 0.4,
                    "currency": "EUR",
                    "stock": 50,
                    "has_footprint": true,
                    "has_3d_model": true,
                    "has_pinout": true,
                    "lifecycle": "Active"
                },
                {
                    "mpn": "NO-CAD",
                    "manufacturer": "Demo",
                    "has_footprint": false,
                    "has_3d_model": false,
                    "has_pinout": false
                }
            ]
        }))]);
        let http = Arc::new(
            HttpClient::new(Duration::from_secs(2), 1024 * 1024)
                .with_transport(transport.clone())
                .with_retries(0, Duration::ZERO),
        );
        let request = ProviderSearchRequest {
            query: "NE555P".to_string(),
            require_footprint: true,
            ..Default::default()
        };
        let response =
            search_providers_with_http(&[generic_provider(5, "Proveedor X")], &request, Some(http));
        assert_eq!(response.results.len(), 1);
        let result = &response.results[0];
        assert_eq!(result.provider_name, "Proveedor X");
        assert_eq!(result.mpn, "NE555P");
        assert_eq!(result.sku, "SKU-1");
        assert_eq!(result.unit_price, Some(0.4));
        assert_eq!(result.stock, Some(50));
        assert!(result.available);
        assert!(result.has_footprint && result.has_3d_model && result.has_pinout);
        let requests = transport.requests();
        assert_eq!(requests.len(), 1);
        assert!(requests[0].url.contains("q=NE555P"));
        assert!(requests[0].url.contains("key=APIKEY"));
        let expected_basic = format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode("user:pass")
        );
        assert_eq!(
            requests[0].headers.get("Authorization").unwrap(),
            &expected_basic
        );
    }

    #[test]
    fn respects_enabled_selected_provider_and_provider_errors() {
        let transport = MockTransport::new(vec![json_response(serde_json::json!([]))]);
        let http = Arc::new(
            HttpClient::new(Duration::from_secs(2), 1024 * 1024)
                .with_transport(transport.clone())
                .with_retries(0, Duration::ZERO),
        );
        let mut disabled = generic_provider(1, "Deshabilitado");
        disabled.enabled = false;
        let selected = generic_provider(2, "Seleccionado");
        let other = generic_provider(3, "Otro");
        let request = ProviderSearchRequest {
            query: "NE555P".to_string(),
            provider_id: Some(2),
            ..Default::default()
        };
        let response =
            search_providers_with_http(&[disabled, selected, other], &request, Some(http));
        assert!(response.provider_errors.is_empty());
        assert_eq!(transport.requests().len(), 1);
    }

    #[test]
    fn mouser_provider_maps_components_to_unified_result() {
        let transport = MockTransport::new(vec![json_response(serde_json::json!({
            "SearchResults": { "Parts": [{
                "ManufacturerPartNumber": "NE555P",
                "MouserPartNumber": "595-NE555P",
                "Manufacturer": "Texas Instruments",
                "Description": "Temporizador",
                "DataSheetUrl": "https://example.test/ne555.pdf",
                "ProductDetailUrl": "https://www.mouser.com/ProductDetail/595-NE555P",
                "AvailabilityInStock": "100",
                "LifecycleStatus": "Active",
                "PriceBreaks": [{"Quantity": 1, "Price": "0,90 €", "RawPrice": 0.9, "Currency": "EUR"}]
            }] }
        }))]);
        let http = Arc::new(
            HttpClient::new(Duration::from_secs(2), 1024 * 1024)
                .with_transport(transport.clone())
                .with_retries(0, Duration::ZERO),
        );
        let provider = ProviderConfig {
            id: 1,
            name: "Mouser".to_string(),
            kind: "mouser".to_string(),
            url: "https://api.mouser.com".to_string(),
            api_key: "test-key".to_string(),
            enabled: true,
            supports_datasheet: true,
            ..Default::default()
        };
        let request = ProviderSearchRequest {
            query: "NE555P".to_string(),
            provider_id: Some(1),
            ..Default::default()
        };
        let response = search_providers_with_http(&[provider], &request, Some(http));
        assert!(
            response.provider_errors.is_empty(),
            "{:?}",
            response.provider_errors
        );
        assert_eq!(response.results.len(), 1);
        let result = &response.results[0];
        assert_eq!(result.provider_kind, "mouser");
        assert_eq!(result.mpn, "NE555P");
        assert_eq!(result.sku, "595-NE555P");
        assert_eq!(result.stock, Some(100));
        assert_eq!(result.unit_price, Some(0.9));
        assert!(result.has_datasheet);
        assert!(!result.has_footprint);
    }

    #[test]
    fn digikey_oauth_and_keyword_search_maps_product() {
        let transport = MockTransport::new(vec![
            json_response(serde_json::json!({
                "access_token": "TOKEN123",
                "expires_in": 1799,
                "token_type": "Bearer"
            })),
            json_response(serde_json::json!({
                "ProductsCount": 1,
                "Products": [{
                    "ManufacturerProductNumber": "NE555P",
                    "Manufacturer": { "Name": "Texas Instruments" },
                    "Description": { "ProductDescription": "Temporizador 555" },
                    "DatasheetUrl": "https://example.test/ne555.pdf",
                    "ProductUrl": "https://www.digikey.com/en/products/detail/texas-instruments/NE555P/277652",
                    "ProductStatus": { "Status": "Active" },
                    "ProductVariations": [{
                        "DigiKeyProductNumber": "296-17005-5-ND",
                        "QuantityAvailable": 1500,
                        "StandardPricing": [
                            { "BreakQuantity": 1, "UnitPrice": 0.52, "TotalPrice": 0.52 },
                            { "BreakQuantity": 10, "UnitPrice": 0.42, "TotalPrice": 4.2 }
                        ],
                        "ProductStatus": { "Status": "Active" },
                        "Media": [{ "MediaType": "Datasheet", "Url": "https://example.test/ne555.pdf" }]
                    }]
                }]
            })),
        ]);
        let http = Arc::new(
            HttpClient::new(Duration::from_secs(2), 1024 * 1024)
                .with_transport(transport.clone())
                .with_retries(0, Duration::ZERO),
        );
        let provider = ProviderConfig {
            id: 9,
            name: "DigiKey".to_string(),
            kind: "digikey".to_string(),
            url: "https://api.digikey.com".to_string(),
            username: "client-id".to_string(),
            password: "client-secret".to_string(),
            enabled: true,
            supports_datasheet: true,
            ..Default::default()
        };
        let request = ProviderSearchRequest {
            query: "NE555P".to_string(),
            provider_id: Some(9),
            require_datasheet: true,
            ..Default::default()
        };
        let response = search_providers_with_http(&[provider], &request, Some(http));
        assert!(
            response.provider_errors.is_empty(),
            "{:?}",
            response.provider_errors
        );
        assert_eq!(response.results.len(), 1);
        let result = &response.results[0];
        assert_eq!(result.provider_kind, "digikey");
        assert_eq!(result.provider_name, "DigiKey");
        assert_eq!(result.mpn, "NE555P");
        assert_eq!(result.manufacturer, "Texas Instruments");
        assert_eq!(result.sku, "296-17005-5-ND");
        assert_eq!(result.stock, Some(1500));
        assert_eq!(result.unit_price, Some(0.52));
        assert_eq!(result.currency, "EUR");
        assert!(result.available);
        assert!(result.has_datasheet);
        assert_eq!(result.lifecycle_label, "Activo");
        let requests = transport.requests();
        assert_eq!(requests.len(), 2);
        assert!(requests[0].url.ends_with("/v1/oauth2/token"));
        assert!(!requests[0].url.contains("client-secret"));
        let token_body = String::from_utf8_lossy(requests[0].body.as_ref().unwrap()).to_string();
        assert!(token_body.contains("grant_type=client_credentials"));
        assert!(requests[1].url.ends_with("/products/v4/search/keyword"));
        assert_eq!(
            requests[1].headers.get("Authorization").map(String::as_str),
            Some("Bearer TOKEN123")
        );
        assert_eq!(
            requests[1]
                .headers
                .get("X-DIGIKEY-Client-Id")
                .map(String::as_str),
            Some("client-id")
        );
        let search_body = String::from_utf8_lossy(requests[1].body.as_ref().unwrap()).to_string();
        assert!(search_body.contains("\"Keywords\":\"NE555P\""));
    }

    #[test]
    fn digikey_without_credentials_reports_clear_error() {
        let provider = ProviderConfig {
            id: 9,
            name: "DigiKey".to_string(),
            kind: "digikey".to_string(),
            url: "https://api.example.test".to_string(),
            enabled: true,
            ..Default::default()
        };
        let request = ProviderSearchRequest {
            query: "NE555P".to_string(),
            ..Default::default()
        };
        let response = search_providers_with_http(&[provider], &request, None);
        assert!(response.results.is_empty());
        assert_eq!(response.provider_errors.len(), 1);
        assert!(response.provider_errors[0].contains("Client ID"));
    }

    #[test]
    fn farnell_v15_search_maps_products_and_prices() {
        let transport = MockTransport::new(vec![json_response(serde_json::json!({
            "keywordSearchReturn": {
                "numberOfResults": 1,
                "products": [{
                    "sku": "1360825",
                    "displayName": "TEXAS INSTRUMENTS - NE555P - TIMER",
                    "productStatus": "defaultStatus",
                    "datasheets": [{
                        "type": "T",
                        "description": "Technical Data Sheet",
                        "url": "https://example.test/ne555.pdf"
                    }],
                    "prices": [
                        { "from": 10, "to": 90, "cost": 0.78 },
                        { "from": 100, "to": 490, "cost": 0.62 }
                    ],
                    "inv": 518,
                    "brandName": "Texas Instruments",
                    "translatedManufacturerPartNumber": "NE555P",
                    "productURL": "https://es.farnell.com/texas-instruments/ne555p/timer/dp/1360825",
                    "releaseStatusCode": 4
                }]
            }
        }))]);
        let http = Arc::new(
            HttpClient::new(Duration::from_secs(2), 1024 * 1024)
                .with_transport(transport.clone())
                .with_retries(0, Duration::ZERO),
        );
        let provider = ProviderConfig {
            id: 11,
            name: "Farnell".to_string(),
            kind: "farnell".to_string(),
            url: "https://api.element14.com".to_string(),
            username: "es.farnell.com".to_string(),
            api_key: "farnell-api-key".to_string(),
            enabled: true,
            supports_datasheet: true,
            ..Default::default()
        };
        let request = ProviderSearchRequest {
            query: "NE555P".to_string(),
            provider_id: Some(11),
            require_datasheet: true,
            ..Default::default()
        };
        let response = search_providers_with_http(&[provider], &request, Some(http));
        assert!(
            response.provider_errors.is_empty(),
            "{:?}",
            response.provider_errors
        );
        assert_eq!(response.results.len(), 1);
        let result = &response.results[0];
        assert_eq!(result.provider_kind, "farnell");
        assert_eq!(result.provider_name, "Farnell");
        assert_eq!(result.mpn, "NE555P");
        assert_eq!(result.manufacturer, "Texas Instruments");
        assert_eq!(result.sku, "1360825");
        assert_eq!(result.stock, Some(518));
        assert!(result.available);
        assert_eq!(result.unit_price, Some(0.78));
        assert_eq!(result.currency, "EUR");
        assert!(result.has_datasheet);
        assert!(!result.has_footprint && !result.has_3d_model && !result.has_pinout);
        assert_eq!(result.lifecycle_label, "Activo");
        assert_eq!(
            result.product_url,
            "https://es.farnell.com/texas-instruments/ne555p/timer/dp/1360825"
        );
        let requests = transport.requests();
        assert_eq!(requests.len(), 1);
        let url = &requests[0].url;
        assert!(url.starts_with("https://api.element14.com/catalog/products?"));
        assert!(url.contains("versionNumber=1.5"));
        assert!(url.contains("term=any%3ANE555P"));
        assert!(url.contains("storeInfo.id=es.farnell.com"));
        assert!(url.contains("resultsSettings.responseGroup=large"));
        assert!(url.contains("callInfo.responseDataFormat=JSON"));
        assert!(url.contains("callInfo.apiKey=farnell-api-key"));
        assert_eq!(
            requests[0].headers.get("Accept").map(String::as_str),
            Some("application/json")
        );
    }

    #[test]
    fn farnell_without_api_key_reports_clear_error() {
        let provider = ProviderConfig {
            id: 11,
            name: "Farnell".to_string(),
            kind: "farnell".to_string(),
            url: "https://api.example.test".to_string(),
            username: "es.farnell.com".to_string(),
            enabled: true,
            ..Default::default()
        };
        let request = ProviderSearchRequest {
            query: "NE555P".to_string(),
            ..Default::default()
        };
        let response = search_providers_with_http(&[provider], &request, None);
        assert!(response.results.is_empty());
        assert_eq!(response.provider_errors.len(), 1);
        assert!(response.provider_errors[0].contains("API Key"));
    }
}

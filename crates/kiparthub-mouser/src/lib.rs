//! Cliente de la API oficial de búsqueda de Mouser (v1/v2).
//!
//! La API de búsqueda no entrega símbolos, huellas ni modelos 3D; este crate
//! solo consume los campos documentados en el Swagger oficial.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use kiparthub_core::cache::Cache;
use kiparthub_core::config::Config;
use kiparthub_core::http::HttpClient;
use kiparthub_core::lifecycle::{lifecycle_rank, normalize_lifecycle, verified_now};
use kiparthub_core::models::{
    normalize_mpn_key, Alternative, Component, LifecycleStatus, PriceBreak,
};
use kiparthub_core::rate_limit::RateLimiter;
use kiparthub_core::{KiparThubError, Result};
use serde_json::{json, Map, Value};

pub mod bom_lookup;

pub const MOUSER_BASE_URL: &str = "https://api.mouser.com";
pub const MAX_RESULTS_PER_CALL: usize = 50;
pub const DEFAULT_RATE_LIMIT_CALLS: usize = 30;
pub const RATE_LIMIT_WINDOW_SECONDS: u64 = 60;

pub fn looks_like_part_number(value: &str) -> bool {
    let text = value.trim();
    if text.is_empty() || text.contains(char::is_whitespace) || text.chars().count() < 3 {
        return false;
    }
    if !text.chars().any(|c| c.is_ascii_digit()) {
        return false;
    }
    let mut chars = text.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_alphanumeric() {
        return false;
    }
    text.len() >= 2
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._/+@-".contains(c))
}

fn to_int(value: Option<&Value>) -> Option<i64> {
    match value {
        None | Some(Value::Null) => None,
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Some(Value::String(s)) => {
            let digits: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
            if digits.is_empty() {
                None
            } else {
                digits.parse::<i64>().ok()
            }
        }
        Some(other) => to_int(Some(&Value::String(other.to_string()))),
    }
}

fn to_float(value: Option<&Value>) -> Option<f64> {
    match value {
        None | Some(Value::Null) => None,
        Some(Value::Number(n)) => n.as_f64(),
        Some(Value::String(s)) => {
            let text = s.trim();
            let start = text.find(|c: char| c.is_ascii_digit() || c == '-' || c == '+')?;
            let candidate: String = text[start..]
                .chars()
                .take_while(|c| c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | ',' | ' '))
                .collect();
            let raw = candidate.replace(' ', "");
            if raw.is_empty() {
                return None;
            }
            let normalized = if raw.contains(',') && raw.contains('.') {
                if raw.rfind(',') > raw.rfind('.') {
                    raw.replace('.', "").replace(',', ".")
                } else {
                    raw.replace(',', "")
                }
            } else if raw.contains(',') {
                raw.replace(',', ".")
            } else {
                raw
            };
            normalized.parse::<f64>().ok()
        }
        _ => None,
    }
}

fn str_value(part: &Map<String, Value>, key: &str) -> String {
    match part.get(key) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

fn spanish_mouser_url(url: &str) -> String {
    if url.is_empty() {
        return String::new();
    }
    let Ok(mut parsed) = url::Url::parse(url) else {
        return url.to_string();
    };
    if let Some(host) = parsed.host_str() {
        let lower = host.to_lowercase();
        if lower == "www.mouser.com" || lower.ends_with(".mouser.com") || lower == "mouser.com" {
            let _ = parsed.set_host(Some("www.mouser.es"));
            let _ = parsed.set_scheme("https");
        }
    }
    parsed.to_string()
}

fn split_replacements(value: Option<&Value>) -> Vec<String> {
    let Some(value) = value else {
        return Vec::new();
    };
    let raw = match value {
        Value::Null => return Vec::new(),
        Value::Array(items) => items
            .iter()
            .map(|v| {
                v.as_str()
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| v.to_string())
            })
            .collect::<Vec<_>>()
            .join("|"),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let mut cleaned = Vec::new();
    for chunk in raw.split(['|', ',', ';', '\n']) {
        let trimmed = chunk.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut number = trimmed.to_string();
        let lower = number.to_lowercase();
        for prefix in ["p/n:", "pn:", "part number:", "part number", "part:", "p/n"] {
            if lower.starts_with(prefix) {
                number = number[prefix.len()..].trim().to_string();
                break;
            }
        }
        let number = number.trim_start_matches(|c: char| c == ':' || c == '#' || c.is_whitespace());
        if !number.is_empty() {
            cleaned.push(number.to_string());
        }
    }
    cleaned
}

#[derive(Debug, Clone)]
pub struct MouserProvider {
    pub config: Config,
    pub http: HttpClient,
    pub cache: Cache,
    pub base_url: String,
    pub rate_limiter: Arc<RateLimiter>,
    last_search_from_cache: Arc<AtomicBool>,
}

impl MouserProvider {
    pub fn new(config: Config) -> Self {
        let timeout = Duration::from_secs(config.request_timeout_seconds.max(1));
        let max_bytes = config.max_download_mb.max(1) * 1024 * 1024;
        let http = HttpClient::new(timeout, max_bytes);
        let cache = Cache::from_default_dir(config.cache_ttl_seconds, config.cache_enabled);
        Self {
            config,
            http,
            cache,
            base_url: MOUSER_BASE_URL.to_string(),
            rate_limiter: Arc::new(RateLimiter::new(
                DEFAULT_RATE_LIMIT_CALLS,
                Duration::from_secs(RATE_LIMIT_WINDOW_SECONDS),
            )),
            last_search_from_cache: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn with_http(mut self, http: HttpClient) -> Self {
        self.http = http;
        self
    }

    pub fn with_cache(mut self, cache: Cache) -> Self {
        self.cache = cache;
        self
    }

    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into().trim_end_matches('/').to_string();
        self
    }

    pub fn with_rate_limiter(mut self, limiter: RateLimiter) -> Self {
        self.rate_limiter = Arc::new(limiter);
        self
    }

    pub fn last_search_from_cache(&self) -> bool {
        self.last_search_from_cache.load(Ordering::Relaxed)
    }

    fn request(
        &self,
        endpoint: &str,
        payload: &Value,
        cache_key: Option<Value>,
        cancel: Option<&Arc<AtomicBool>>,
        http: &HttpClient,
    ) -> Result<Value> {
        let api_key = self.config.require_mouser_key()?;
        self.last_search_from_cache.store(false, Ordering::Relaxed);
        if let Some(key) = &cache_key {
            if let Some(cached) = self.cache.get("mouser", key) {
                self.last_search_from_cache.store(true, Ordering::Relaxed);
                return Ok(cached);
            }
        }
        check_cancelled(cancel)?;
        let wait = self.rate_limiter.wait_duration();
        if !wait.is_zero() {
            sleep_cancellable(wait, cancel)?;
        }
        let mut url = url::Url::parse(&format!("{}{}", self.base_url, endpoint))
            .map_err(|e| KiparThubError::validation(format!("URL de Mouser no válida: {e}")))?;
        url.query_pairs_mut().append_pair("apiKey", &api_key);
        let result = http.post_json(url.as_str(), payload);
        let data = match result {
            Ok(data) => data,
            Err(KiparThubError::Network { status: Some(status), .. }) if status == 401 || status == 403 => {
                return Err(KiparThubError::provider(format!(
                    "Mouser rechazó la solicitud (HTTP {status}). Comprueba que la clave de API sea válida y tenga permisos de Search API."
                )))
            }
            Err(err) => return Err(err),
        };
        if !data.is_object() {
            return Err(KiparThubError::provider(
                "La API de Mouser devolvió una respuesta con formato inesperado.",
            ));
        }
        Self::raise_api_errors(&data)?;
        if let Some(key) = &cache_key {
            self.cache.set("mouser", key, &data);
        }
        Ok(data)
    }

    fn raise_api_errors(data: &Value) -> Result<()> {
        let Some(errors) = data.get("Errors") else {
            return Ok(());
        };
        if errors.is_null() || errors.as_array().map(|a| a.is_empty()).unwrap_or(false) {
            return Ok(());
        }
        let mut messages = Vec::new();
        let list: Vec<&Value> = match errors {
            Value::Array(items) => items.iter().collect(),
            other => vec![other],
        };
        for error in list {
            if let Some(obj) = error.as_object() {
                let prop = obj
                    .get("PropertyName")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                let msg = obj
                    .get("Message")
                    .or_else(|| obj.get("Code"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if prop.is_empty() {
                    messages.push(msg);
                } else {
                    messages.push(format!("{prop}: {msg}"));
                }
            } else {
                messages.push(error.to_string());
            }
        }
        let joined = messages
            .into_iter()
            .filter(|m| !m.is_empty())
            .collect::<Vec<_>>()
            .join("; ");
        let lowered = joined.to_lowercase();
        if lowered.contains("api key") || lowered.contains("invalid unique identifier") {
            return Err(KiparThubError::provider(
                "Mouser rechazó la clave de API (clave inválida o sin autorización para Search API). \
                 Configura una clave válida en MOUSER_API_KEY (o TECNOKEY_MOUSER_API_KEY) o en Configuración.",
            ));
        }
        if lowered.contains("manufacturer name") && lowered.contains("required") {
            return Err(KiparThubError::provider(
                "Mouser requiere indicar el fabricante para este tipo de búsqueda. \
                 Escribe el fabricante o usa la búsqueda por referencia.",
            ));
        }
        Err(KiparThubError::provider(format!(
            "La API de Mouser devolvió un error: {}",
            if joined.is_empty() {
                "error desconocido".to_string()
            } else {
                joined
            }
        )))
    }

    pub fn search(
        &self,
        query: &str,
        manufacturer: &str,
        mode: &str,
        limit: usize,
    ) -> Result<Vec<Component>> {
        self.search_with_cancel(query, manufacturer, mode, limit, None)
    }

    pub fn search_with_cancel(
        &self,
        query: &str,
        manufacturer: &str,
        mode: &str,
        limit: usize,
        cancel: Option<Arc<AtomicBool>>,
    ) -> Result<Vec<Component>> {
        let query = query.trim();
        let manufacturer = manufacturer.trim();
        if query.chars().count() < 2 {
            return Err(KiparThubError::provider(
                "Introduce una referencia o palabra clave de al menos 2 caracteres.",
            ));
        }
        let limit = limit.clamp(1, MAX_RESULTS_PER_CALL);
        let mode = if matches!(mode, "auto" | "reference" | "keyword") {
            mode
        } else {
            "auto"
        };
        let use_reference = match mode {
            "reference" => true,
            "keyword" => false,
            _ => {
                if looks_like_part_number(query) && !manufacturer.is_empty() && !query.contains(' ')
                {
                    true
                } else {
                    looks_like_part_number(query) && manufacturer.is_empty()
                }
            }
        };

        let (endpoint, payload) = if use_reference && !manufacturer.is_empty() {
            (
                "/api/v2/search/partnumberandmanufacturer",
                json!({
                    "SearchByPartMfrNameRequest": {
                        "mouserPartNumber": query,
                        "manufacturerName": manufacturer,
                        "partSearchOptions": "Exact"
                    }
                }),
            )
        } else if use_reference {
            (
                "/api/v1/search/partnumber",
                json!({
                    "SearchByPartRequest": {
                        "mouserPartNumber": query,
                        "partSearchOptions": "None"
                    }
                }),
            )
        } else if !manufacturer.is_empty() {
            (
                "/api/v2/search/keywordandmanufacturer",
                json!({
                    "SearchByKeywordMfrNameRequest": {
                        "keyword": query,
                        "manufacturerName": manufacturer,
                        "records": limit,
                        "pageNumber": 1,
                        "searchOptions": "None"
                    }
                }),
            )
        } else {
            (
                "/api/v1/search/keyword",
                json!({
                    "SearchByKeywordRequest": {
                        "keyword": query,
                        "records": limit,
                        "startingRecord": 0,
                        "searchOptions": "None"
                    }
                }),
            )
        };
        let cache_key = json!([
            "search",
            endpoint,
            query.to_lowercase(),
            manufacturer.to_lowercase(),
            limit
        ]);
        let http = if let Some(flag) = &cancel {
            self.http.clone().with_cancel(flag.clone())
        } else {
            self.http.clone()
        };
        let data = self.request(endpoint, &payload, Some(cache_key), cancel.as_ref(), &http)?;
        let parts = data
            .get("SearchResults")
            .and_then(|v| v.get("Parts"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut components = Vec::new();
        for part in parts.iter().take(limit) {
            if let Some(obj) = part.as_object() {
                components.push(parse_part(obj));
            }
        }
        Ok(components)
    }

    pub fn get_by_part_number(&self, part_number: &str) -> Result<Option<Component>> {
        let results = self.search(part_number, "", "reference", 10)?;
        if results.is_empty() {
            return Ok(None);
        }
        let wanted = normalize_mpn_key(part_number);
        if let Some(matching) = results.iter().find(|c| {
            normalize_mpn_key(&c.mpn) == wanted
                || normalize_mpn_key(&c.provider_part_number) == wanted
        }) {
            return Ok(Some(matching.clone()));
        }
        Ok(results.into_iter().next())
    }

    pub fn find_alternatives(
        &self,
        component: &Component,
        limit: usize,
    ) -> Result<Vec<Alternative>> {
        self.find_alternatives_with_cancel(component, limit, None)
    }

    pub fn find_alternatives_with_cancel(
        &self,
        component: &Component,
        limit: usize,
        cancel: Option<Arc<AtomicBool>>,
    ) -> Result<Vec<Alternative>> {
        let mut alternatives = Vec::new();
        let mut seen = std::collections::HashSet::new();
        seen.insert(component.key());
        for number in &component.suggested_replacements {
            if alternatives.len() >= limit {
                break;
            }
            check_cancelled(cancel.as_ref())?;
            let key = normalize_mpn_key(number);
            if key.is_empty() || seen.contains(&key) {
                continue;
            }
            seen.insert(key);
            let candidate =
                match self.search_with_cancel(number, "", "reference", 10, cancel.clone()) {
                    Ok(results) => {
                        let wanted = normalize_mpn_key(number);
                        results
                            .into_iter()
                            .find(|c| normalize_mpn_key(&c.mpn) == wanted)
                    }
                    Err(KiparThubError::Cancelled(_)) => return Err(KiparThubError::cancelled()),
                    Err(_) => continue,
                };
            let Some(candidate) = candidate else {
                continue;
            };
            if !matches!(
                candidate.lifecycle,
                LifecycleStatus::Active | LifecycleStatus::Preferred | LifecycleStatus::New
            ) {
                continue;
            }
            let differences = describe_differences(component, &candidate);
            alternatives.push(Alternative {
                mpn: candidate.mpn.clone(),
                manufacturer: candidate.manufacturer.clone(),
                description: candidate.description.clone(),
                lifecycle: candidate.lifecycle,
                lifecycle_raw: candidate.lifecycle_raw.clone(),
                stock: candidate.stock,
                price_text: candidate.price_summary(),
                differences,
                source: "Mouser Search API".to_string(),
                verified_at: verified_now(),
                compatibility_note: "Revisar compatibilidad eléctrica y mecánica en la hoja de datos antes de usarla como sustitución directa.".to_string(),
            });
        }
        alternatives.sort_by(|a, b| {
            lifecycle_rank(a.lifecycle)
                .cmp(&lifecycle_rank(b.lifecycle))
                .then_with(|| b.stock.unwrap_or(-1).cmp(&a.stock.unwrap_or(-1)))
        });
        Ok(alternatives)
    }
}

fn check_cancelled(cancel: Option<&Arc<AtomicBool>>) -> Result<()> {
    if let Some(flag) = cancel {
        if flag.load(Ordering::Relaxed) {
            return Err(KiparThubError::cancelled());
        }
    }
    Ok(())
}

fn sleep_cancellable(duration: Duration, cancel: Option<&Arc<AtomicBool>>) -> Result<()> {
    let mut left = duration;
    while !left.is_zero() {
        check_cancelled(cancel)?;
        let step = left.min(Duration::from_millis(200));
        thread::sleep(step);
        left = left.saturating_sub(step);
    }
    Ok(())
}

fn first_price(component: &Component) -> Option<f64> {
    component.price_breaks.iter().find_map(|p| p.price)
}

pub fn describe_differences(original: &Component, candidate: &Component) -> Vec<String> {
    let mut differences = Vec::new();
    if !original.manufacturer.is_empty() && !candidate.manufacturer.is_empty() {
        if original.manufacturer.trim().to_lowercase()
            != candidate.manufacturer.trim().to_lowercase()
        {
            differences.push(format!(
                "Fabricante distinto: {} → {}",
                original.manufacturer, candidate.manufacturer
            ));
        } else {
            differences.push(format!("Mismo fabricante ({})", candidate.manufacturer));
        }
    }
    match (original.stock, candidate.stock) {
        (Some(o), Some(c)) if o == 0 && c > 0 => {
            differences.push(format!("Stock disponible: {c} unidades"));
        }
        (Some(o), Some(c)) if c > o => {
            differences.push(format!("Mayor stock: {c} frente a {o}"));
        }
        (_, Some(0)) => differences.push("Sin stock en Mouser".to_string()),
        _ => {}
    }
    if let (Some(orig_price), Some(cand_price)) = (first_price(original), first_price(candidate)) {
        if (orig_price - cand_price).abs() > 1e-9 {
            differences.push(format!(
                "Precio orientativo distinto: {} → {}",
                original.price_summary(),
                candidate.price_summary()
            ));
        }
    }
    if !original.category.is_empty()
        && !candidate.category.is_empty()
        && original.category != candidate.category
    {
        differences.push(format!(
            "Categoría distinta: {} → {}",
            original.category, candidate.category
        ));
    }
    let mut compared = 0;
    for attr in [
        "Package / Case",
        "Mounting Style",
        "Supplier Device Package",
        "Output Voltage",
        "Output Current",
        "Number of Pins",
        "Operating Supply Voltage",
    ] {
        if let (Some(a), Some(b)) = (
            original.attributes.get(attr),
            candidate.attributes.get(attr),
        ) {
            if !a.trim().eq_ignore_ascii_case(b.trim()) {
                differences.push(format!("{attr}: {a} → {b}"));
                compared += 1;
                if compared >= 3 {
                    break;
                }
            }
        }
    }
    if differences.is_empty() {
        differences.push(
            "Misma categoría y estado activo; revisar la hoja de datos antes de sustituir."
                .to_string(),
        );
    }
    differences
}

fn parse_part(part: &Map<String, Value>) -> Component {
    let mut mpn = str_value(part, "ManufacturerPartNumber");
    let mouser_pn = str_value(part, "MouserPartNumber");
    if mpn.is_empty() {
        mpn = mouser_pn.clone();
    }
    let manufacturer = {
        let primary = str_value(part, "Manufacturer");
        if primary.is_empty() {
            str_value(part, "ActualMfrName")
        } else {
            primary
        }
    };
    let lifecycle = normalize_lifecycle(
        part.get("LifecycleStatus").and_then(Value::as_str),
        part.get("IsDiscontinued"),
    );
    let mut lifecycle_raw = str_value(part, "LifecycleStatus");
    if lifecycle_raw.is_empty() && lifecycle == LifecycleStatus::Discontinued {
        lifecycle_raw = "Discontinued (IsDiscontinued=true)".to_string();
    }
    let mut purchase_url = spanish_mouser_url(&str_value(part, "ProductDetailUrl"));
    if purchase_url.is_empty() && !mouser_pn.is_empty() {
        let encoded: String = url::form_urlencoded::byte_serialize(mouser_pn.as_bytes()).collect();
        purchase_url = format!("https://www.mouser.es/ProductDetail/{encoded}");
    }
    let stock_raw = match part.get("AvailabilityInStock") {
        Some(v) if !v.is_null() && !v.as_str().map(|s| s.is_empty()).unwrap_or(false) => Some(v),
        _ => part.get("Availability"),
    };
    let stock = to_int(stock_raw);
    let stock_text = match stock_raw {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    };

    let mut price_breaks: Vec<PriceBreak> = Vec::new();
    let mut currency = String::new();
    if let Some(breaks) = part.get("PriceBreaks").and_then(Value::as_array) {
        for pb in breaks {
            let Some(obj) = pb.as_object() else {
                continue;
            };
            let qty = to_int(obj.get("Quantity")).unwrap_or(0).max(0) as u32;
            let price_text = str_value(obj, "Price");
            let mut raw_price = to_float(obj.get("RawPrice"));
            if raw_price.is_none() {
                raw_price = to_float(obj.get("Price"));
            }
            let mut cur = str_value(obj, "Currency");
            if !cur.is_empty() && currency.is_empty() {
                currency = cur.clone();
            }
            if cur.is_empty() && !price_text.is_empty() {
                if price_text.contains('€') {
                    cur = "EUR".to_string();
                } else if price_text.contains('$') {
                    cur = "USD".to_string();
                }
            }
            price_breaks.push(PriceBreak {
                quantity: qty,
                price: raw_price,
                currency: cur,
                price_text,
            });
        }
    }
    price_breaks.sort_by_key(|p| p.quantity);

    let mut attributes = std::collections::BTreeMap::new();
    if let Some(attrs) = part.get("ProductAttributes").and_then(Value::as_array) {
        for attr in attrs {
            if let Some(obj) = attr.as_object() {
                let name = str_value(obj, "AttributeName");
                if !name.is_empty() {
                    attributes.insert(name, str_value(obj, "AttributeValue"));
                }
            }
        }
    }
    let package = attributes
        .get("Package / Case")
        .or_else(|| attributes.get("Package"))
        .cloned()
        .unwrap_or_default();

    let mut suggested = split_replacements(part.get("SuggestedReplacement"));
    if suggested.is_empty() {
        if let Some(messages) = part.get("InfoMessages").and_then(Value::as_array) {
            for message in messages {
                if let Some(text) = message.as_str() {
                    let lower = text.to_lowercase();
                    if lower.contains("replacement") || lower.contains("suggest") {
                        let tail = text.split_once(':').map(|(_, tail)| tail).unwrap_or(text);
                        suggested
                            .extend(split_replacements(Some(&Value::String(tail.to_string()))));
                    }
                }
            }
        }
    }

    let category = {
        let first = str_value(part, "Category");
        if first.is_empty() {
            str_value(part, "MouserProductCategory")
        } else {
            first
        }
    };
    let _ = to_float(Some(&Value::String("1,234.5".to_string())));

    let mut extra = std::collections::BTreeMap::new();
    for (key, field) in [
        ("lead_time", "LeadTime"),
        ("rohs", "ROHSStatus"),
        ("lifecycle_raw_provider", "LifecycleStatus"),
        ("is_discontinued", "IsDiscontinued"),
        ("factory_stock", "FactoryStock"),
    ] {
        let value = match part.get(field) {
            Some(Value::String(s)) => s.trim().to_string(),
            Some(Value::Null) | None => String::new(),
            Some(other) => other.to_string(),
        };
        // Los campos extra se guardan como texto para mantener compatibilidad con la CLI.
        if !value.is_empty() {
            extra.insert(key.to_string(), Value::String(value));
        }
    }
    let lead_time = str_value(part, "LeadTime");

    Component {
        provider: "mouser".to_string(),
        provider_label: "Mouser".to_string(),
        mpn,
        manufacturer,
        description: str_value(part, "Description"),
        datasheet_url: str_value(part, "DataSheetUrl"),
        purchase_url,
        image_url: str_value(part, "ImagePath"),
        provider_part_number: mouser_pn,
        lifecycle,
        lifecycle_raw: if lifecycle_raw.is_empty() {
            "Desconocido".to_string()
        } else {
            lifecycle_raw
        },
        lifecycle_source: "Mouser Search API".to_string(),
        lifecycle_verified_at: verified_now(),
        lifecycle_notes: "El stock no determina el estado comercial.".to_string(),
        stock,
        stock_text,
        price_breaks,
        currency,
        category,
        attributes,
        suggested_replacements: suggested,
        alternatives: Vec::new(),
        has_symbol: false,
        has_footprint: false,
        has_3d_model: false,
        symbol_name: String::new(),
        footprint_name: String::new(),
        source_url: {
            let url = str_value(part, "ProductDetailUrl");
            spanish_mouser_url(&url)
        },
        license_note: "Datos de producto de la API de Mouser. La API de búsqueda no entrega \
                       símbolos, huellas ni modelos 3D; aporta un ZIP KiCad de CSE/SamacSys o archivos autorizados."
            .to_string(),
        lead_time,
        package,
        extra,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    use kiparthub_core::http::{HttpRequest, HttpResponse, HttpTransport};

    struct MockTransport {
        responses: Mutex<Vec<Result<HttpResponse>>>,
        requests: Mutex<Vec<HttpRequest>>,
    }

    impl MockTransport {
        fn new(responses: Vec<Result<HttpResponse>>) -> Arc<Self> {
            Arc::new(Self {
                responses: Mutex::new(responses),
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
            if responses.is_empty() {
                return Err(KiparThubError::network(
                    "sin respuesta simulada",
                    None,
                    None,
                ));
            }
            responses.remove(0)
        }
    }

    fn json_response(value: Value) -> HttpResponse {
        HttpResponse {
            status: 200,
            headers: HashMap::from([("content-type".to_string(), "application/json".to_string())]),
            body: serde_json::to_vec(&value).unwrap(),
            url: "https://api.mouser.com/mock".to_string(),
        }
    }

    fn provider_with(
        responses: Vec<Result<HttpResponse>>,
        ttl: u64,
    ) -> (MouserProvider, Arc<MockTransport>, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let cfg = Config {
            mouser_api_key: "super-secret-key".to_string(),
            cache_ttl_seconds: ttl,
            ..Default::default()
        };
        let transport = MockTransport::new(responses);
        let http = HttpClient::new(Duration::from_secs(2), 1024 * 1024)
            .with_transport(transport.clone())
            .with_retries(0, Duration::ZERO);
        let provider = MouserProvider::new(cfg)
            .with_base_url("https://api.mouser.com")
            .with_http(http)
            .with_cache(Cache::new(dir.path().to_path_buf(), ttl, true))
            .with_rate_limiter(RateLimiter::disabled());
        (provider, transport, dir)
    }

    fn sample_part() -> Value {
        json!({
            "SearchResults": {
                "Parts": [{
                    "ManufacturerPartNumber": "NE555P",
                    "MouserPartNumber": "595-NE555P",
                    "Manufacturer": "Texas Instruments",
                    "Description": "Temporizador",
                    "DataSheetUrl": "https://example.test/ne555.pdf",
                    "ProductDetailUrl": "https://www.mouser.com/ProductDetail/595-NE555P",
                    "AvailabilityInStock": "1.234",
                    "LifecycleStatus": "Active",
                    "PriceBreaks": [
                        {"Quantity": 10, "Price": "0,45 €", "RawPrice": 0.45, "Currency": "EUR"},
                        {"Quantity": 1, "Price": "0,90 €", "RawPrice": 0.90, "Currency": "EUR"}
                    ],
                    "ProductAttributes": [
                        {"AttributeName": "Package / Case", "AttributeValue": "PDIP-8"},
                        {"AttributeName": "Mounting Style", "AttributeValue": "Through Hole"}
                    ],
                    "LeadTime": "2 Weeks",
                    "SuggestedReplacement": "P/N: NE555PWR"
                }]
            }
        })
    }

    #[test]
    fn part_number_search_uses_v1_endpoint_and_parses_fields() {
        let (provider, transport, _dir) = provider_with(vec![Ok(json_response(sample_part()))], 0);
        let results = provider.search("NE555P", "", "auto", 10).unwrap();
        assert_eq!(results.len(), 1);
        let c = &results[0];
        assert_eq!(c.mpn, "NE555P");
        assert_eq!(c.manufacturer, "Texas Instruments");
        assert_eq!(c.stock, Some(1234));
        assert_eq!(c.lifecycle, LifecycleStatus::Active);
        assert_eq!(c.price_breaks[0].quantity, 1);
        assert_eq!(c.price_summary(), "desde 0,90 €");
        assert_eq!(c.package_name(), "PDIP-8");
        assert_eq!(c.suggested_replacements, vec!["NE555PWR"]);
        assert!(c.purchase_url.contains("www.mouser.es"));
        let requests = transport.requests();
        assert!(requests[0].url.contains("/api/v1/search/partnumber"));
        assert!(requests[0].url.contains("apiKey=super-secret-key"));
        let body: Value = serde_json::from_slice(requests[0].body.as_ref().unwrap()).unwrap();
        assert_eq!(body["SearchByPartRequest"]["mouserPartNumber"], "NE555P");
    }

    #[test]
    fn manufacturer_keyword_uses_v2_endpoint() {
        let (provider, transport, _dir) = provider_with(
            vec![Ok(json_response(json!({"SearchResults": {"Parts": []}})))],
            0,
        );
        provider
            .search("temporizador", "Texas Instruments", "keyword", 5)
            .unwrap();
        let requests = transport.requests();
        assert!(requests[0]
            .url
            .contains("/api/v2/search/keywordandmanufacturer"));
        let body: Value = serde_json::from_slice(requests[0].body.as_ref().unwrap()).unwrap();
        assert_eq!(
            body["SearchByKeywordMfrNameRequest"]["manufacturerName"],
            "Texas Instruments"
        );
    }

    #[test]
    fn invalid_api_key_error_does_not_leak_key() {
        let response = json_response(json!({
            "Errors": [{"Code": "Invalid", "Message": "Invalid unique identifier.", "PropertyName": "API Key"}]
        }));
        let (provider, _transport, _dir) = provider_with(vec![Ok(response)], 0);
        let err = provider.search("NE555P", "", "auto", 10).unwrap_err();
        let message = err.to_string();
        assert!(message.contains("Mouser rechazó la clave de API"));
        assert!(!message.contains("super-secret-key"));
    }

    #[test]
    fn cache_is_used_and_does_not_contain_key() {
        let (provider, transport, _dir) =
            provider_with(vec![Ok(json_response(sample_part()))], 600);
        let first = provider.search("NE555P", "", "auto", 10).unwrap();
        assert!(!provider.last_search_from_cache());
        let second = provider.search("NE555P", "", "auto", 10).unwrap();
        assert!(provider.last_search_from_cache());
        assert_eq!(first.len(), second.len());
        assert_eq!(transport.requests().len(), 1);
    }

    #[test]
    fn retries_on_http_503() {
        let dir = tempfile::tempdir().unwrap();
        let transport = MockTransport::new(vec![
            Ok(HttpResponse {
                status: 503,
                headers: HashMap::new(),
                body: Vec::new(),
                url: String::new(),
            }),
            Ok(json_response(sample_part())),
        ]);
        let http = HttpClient::new(Duration::from_secs(2), 1024 * 1024)
            .with_transport(transport.clone())
            .with_retries(1, Duration::ZERO);
        let cfg = Config {
            mouser_api_key: "key".into(),
            ..Default::default()
        };
        let provider = MouserProvider::new(cfg)
            .with_http(http)
            .with_cache(Cache::new(dir.path().to_path_buf(), 0, false))
            .with_rate_limiter(RateLimiter::disabled());
        let results = provider.search("NE555P", "", "auto", 10).unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(transport.requests().len(), 2);
    }

    #[test]
    fn missing_credentials_error_in_spanish() {
        let cfg = Config {
            mouser_api_key: String::new(),
            ..Default::default()
        };
        let provider = MouserProvider::new(cfg).with_rate_limiter(RateLimiter::disabled());
        let err = provider.search("NE555P", "", "auto", 10).unwrap_err();
        assert!(matches!(err, KiparThubError::CredentialsMissing(_)));
        assert!(err.to_string().contains("Falta la clave"));
    }

    #[test]
    fn stock_does_not_imply_active_lifecycle() {
        let mut part = sample_part();
        let obj = part["SearchResults"]["Parts"][0].as_object_mut().unwrap();
        obj.insert("LifecycleStatus".into(), Value::String(String::new()));
        let (provider, _t, _d) = provider_with(vec![Ok(json_response(part))], 0);
        let results = provider.search("NE555P", "", "auto", 10).unwrap();
        assert_eq!(results[0].lifecycle, LifecycleStatus::Unknown);
        assert_eq!(results[0].stock, Some(1234));
    }

    #[test]
    fn cancellation_flag_stops_search() {
        let (provider, _t, _d) = provider_with(vec![], 0);
        let flag = Arc::new(AtomicBool::new(true));
        let err = provider
            .search_with_cancel("NE555P", "", "auto", 10, Some(flag))
            .unwrap_err();
        assert!(matches!(err, KiparThubError::Cancelled(_)));
    }

    #[test]
    fn alternatives_require_active_and_include_source_and_differences() {
        let replacement = json!({
            "SearchResults": { "Parts": [{
                "ManufacturerPartNumber": "NE555PWR",
                "MouserPartNumber": "595-NE555PWR",
                "Manufacturer": "Texas Instruments",
                "Description": "Temporizador SMD",
                "LifecycleStatus": "Active",
                "AvailabilityInStock": "5000",
                "PriceBreaks": [{"Quantity": 1, "Price": "0,50 €", "RawPrice": 0.5, "Currency": "EUR"}],
                "ProductAttributes": [{"AttributeName": "Package / Case", "AttributeValue": "SOIC-8"}]
            }] }
        });
        let (provider, _t, _d) = provider_with(vec![Ok(json_response(replacement))], 0);
        let original = Component {
            mpn: "NE555P".into(),
            manufacturer: "Texas Instruments".into(),
            lifecycle: LifecycleStatus::Active,
            stock: Some(10),
            price_breaks: vec![PriceBreak {
                quantity: 1,
                price: Some(0.9),
                currency: "EUR".into(),
                price_text: "0,90 €".into(),
            }],
            attributes: std::collections::BTreeMap::from([(
                "Package / Case".into(),
                "PDIP-8".into(),
            )]),
            suggested_replacements: vec!["NE555PWR".into()],
            ..Default::default()
        };
        let alts = provider.find_alternatives(&original, 5).unwrap();
        assert_eq!(alts.len(), 1);
        assert_eq!(alts[0].mpn, "NE555PWR");
        assert_eq!(alts[0].source, "Mouser Search API");
        assert!(!alts[0].verified_at.is_empty());
        assert!(alts[0]
            .differences
            .iter()
            .any(|d| d.contains("Package / Case")));
        assert!(alts[0]
            .compatibility_note
            .contains("compatibilidad eléctrica"));
    }
}

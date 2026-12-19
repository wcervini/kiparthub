use kiparthub_core::lifecycle::status_label;
use kiparthub_core::models::{normalize_mpn_key, Component};
use kiparthub_core::{KiparThubError, Result};
use kiparthub_kicad::bom::{recalculate_totals, BomRow};
use serde::{Deserialize, Serialize};

use crate::MouserProvider;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BomEnrichResult {
    pub matched: usize,
    pub not_found: usize,
    pub warnings: Vec<String>,
}

fn parse_price_text(text: &str) -> Option<f64> {
    let cleaned: String = text
        .trim()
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

/// Elige la escala de precio de Mouser aplicable a la cantidad indicada
/// (mayor cantidad de la escala que no supere la cantidad pedida; si no hay,
/// la primera escala disponible).
pub fn unit_price_for_quantity(component: &Component, quantity: u32) -> Option<(f64, String)> {
    let qty = quantity.max(1);
    let mut best: Option<&kiparthub_core::models::PriceBreak> = None;
    for pb in &component.price_breaks {
        if pb.price.is_none() && pb.price_text.is_empty() {
            continue;
        }
        if pb.quantity <= qty
            && best
                .map(|current| pb.quantity >= current.quantity)
                .unwrap_or(true)
        {
            best = Some(pb);
        }
    }
    let chosen = best.or_else(|| {
        component
            .price_breaks
            .iter()
            .find(|pb| pb.price.is_some() || !pb.price_text.is_empty())
    })?;
    let price = chosen
        .price
        .or_else(|| parse_price_text(&chosen.price_text))?;
    if !price.is_finite() {
        return None;
    }
    let currency = if !chosen.currency.is_empty() {
        chosen.currency.clone()
    } else if !component.currency.is_empty() {
        component.currency.clone()
    } else {
        "EUR".to_string()
    };
    Some((price, currency))
}

fn row_label(row: &BomRow) -> String {
    if !row.mpn.trim().is_empty() {
        row.mpn.trim().to_string()
    } else if !row.value.trim().is_empty() {
        row.value.trim().to_string()
    } else if !row.references.trim().is_empty() {
        row.references.trim().to_string()
    } else {
        "(sin referencia)".to_string()
    }
}

/// Consulta cada fila en Mouser por SKU (si existe) o MPN/valor, y rellena
/// precio unitario según la cantidad, total, SKU, stock, estado, disponibilidad y URL.
pub fn enrich_bom_rows(provider: &MouserProvider, rows: &mut [BomRow]) -> Result<BomEnrichResult> {
    let mut result = BomEnrichResult::default();
    for row in rows.iter_mut() {
        let query = if !row.supplier_sku.trim().is_empty() {
            row.supplier_sku.trim().to_string()
        } else if !row.mpn.trim().is_empty() {
            row.mpn.trim().to_string()
        } else if !row.value.trim().is_empty() {
            row.value.trim().to_string()
        } else {
            result.warnings.push(format!(
                "{}: sin MPN ni SKU para consultar en Mouser.",
                row_label(row)
            ));
            row.supplier_available = false;
            row.supplier_status = "Sin MPN/SKU".to_string();
            continue;
        };
        let results = match provider.search(&query, "", "reference", 5) {
            Ok(parts) if !parts.is_empty() => parts,
            Ok(_) => {
                result.not_found += 1;
                row.supplier_available = false;
                row.supplier_stock = None;
                row.supplier_status = "No encontrado en Mouser".to_string();
                result.warnings.push(format!(
                    "{}: no se encontró en Mouser (consulta: {query}).",
                    row_label(row)
                ));
                continue;
            }
            Err(KiparThubError::CredentialsMissing(_)) => {
                return Err(KiparThubError::CredentialsMissing(
                    "Falta la clave de la API de Mouser para consultar disponibilidad y precios. \
                     Configúrala en Configuración o en MOUSER_API_KEY."
                        .to_string(),
                ));
            }
            Err(err) => {
                row.supplier_available = false;
                row.supplier_status = "Error consultando Mouser".to_string();
                result.warnings.push(format!("{}: {err}", row_label(row)));
                continue;
            }
        };
        let wanted_mpn = normalize_mpn_key(&row.mpn);
        let wanted_sku = normalize_mpn_key(&row.supplier_sku);
        let wanted_query = normalize_mpn_key(&query);
        let candidate = results
            .iter()
            .find(|candidate| {
                (!wanted_mpn.is_empty() && normalize_mpn_key(&candidate.mpn) == wanted_mpn)
                    || (!wanted_sku.is_empty()
                        && normalize_mpn_key(&candidate.provider_part_number) == wanted_sku)
                    || (normalize_mpn_key(&candidate.mpn) == wanted_query)
                    || (normalize_mpn_key(&candidate.provider_part_number) == wanted_query)
            })
            .or_else(|| {
                if results.len() == 1 {
                    results.first()
                } else if !row.manufacturer.trim().is_empty() {
                    results.iter().find(|candidate| {
                        candidate
                            .manufacturer
                            .trim()
                            .eq_ignore_ascii_case(row.manufacturer.trim())
                    })
                } else {
                    None
                }
            });
        let Some(candidate) = candidate else {
            result.not_found += 1;
            row.supplier_available = false;
            row.supplier_stock = None;
            row.supplier_status = "No encontrado en Mouser".to_string();
            result.warnings.push(format!(
                "{}: Mouser devolvió resultados pero ninguno coincide exactamente.",
                row_label(row)
            ));
            continue;
        };
        result.matched += 1;
        if !candidate.provider_part_number.is_empty() {
            row.supplier_sku = candidate.provider_part_number.clone();
        }
        if !candidate.purchase_url.is_empty() {
            row.supplier_url = candidate.purchase_url.clone();
        }
        row.supplier_stock = candidate.stock;
        row.supplier_available = candidate.stock.map(|stock| stock > 0).unwrap_or(false);
        row.supplier_status = status_label(candidate.lifecycle);
        if let Some((price, currency)) = unit_price_for_quantity(candidate, row.quantity) {
            row.unit_price = price;
            if !currency.is_empty() {
                row.currency = currency;
            }
        }
        if row.supplier.trim().is_empty() {
            row.supplier = "Mouser".to_string();
        }
        if row.manufacturer.trim().is_empty() && !candidate.manufacturer.is_empty() {
            row.manufacturer = candidate.manufacturer.clone();
        }
        if row.description.trim().is_empty() && !candidate.description.is_empty() {
            row.description = candidate.description.clone();
        }
        if row.datasheet.trim().is_empty() && !candidate.datasheet_url.is_empty() {
            row.datasheet = candidate.datasheet_url.clone();
        }
        if row.value.trim().is_empty() && !candidate.mpn.is_empty() {
            row.value = candidate.mpn.clone();
        }
    }
    recalculate_totals(rows);
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashMap, VecDeque};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use kiparthub_core::cache::Cache;
    use kiparthub_core::config::Config;
    use kiparthub_core::http::{HttpClient, HttpRequest, HttpResponse, HttpTransport};
    use kiparthub_core::models::PriceBreak;
    use kiparthub_core::rate_limit::RateLimiter;
    use serde_json::json;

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

    fn provider_with(
        responses: Vec<Result<HttpResponse>>,
    ) -> (MouserProvider, Arc<MockTransport>, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let cfg = Config {
            mouser_api_key: "test-key".into(),
            ..Default::default()
        };
        let transport = MockTransport::new(responses);
        let http = HttpClient::new(Duration::from_secs(2), 1024 * 1024)
            .with_transport(transport.clone())
            .with_retries(0, Duration::ZERO);
        let provider = MouserProvider::new(cfg)
            .with_base_url("https://api.mouser.com")
            .with_http(http)
            .with_cache(Cache::new(dir.path().to_path_buf(), 0, false))
            .with_rate_limiter(RateLimiter::disabled());
        (provider, transport, dir)
    }

    fn json_response(value: serde_json::Value) -> Result<HttpResponse> {
        Ok(HttpResponse {
            status: 200,
            headers: HashMap::from([("content-type".to_string(), "application/json".to_string())]),
            body: serde_json::to_vec(&value).unwrap(),
            url: "https://api.mouser.com/mock".to_string(),
        })
    }

    fn mouser_part() -> serde_json::Value {
        json!({
            "SearchResults": {
                "Parts": [{
                    "ManufacturerPartNumber": "NE555P",
                    "MouserPartNumber": "595-NE555P",
                    "Manufacturer": "Texas Instruments",
                    "Description": "Temporizador",
                    "DataSheetUrl": "https://example.test/ne555.pdf",
                    "ProductDetailUrl": "https://www.mouser.com/ProductDetail/595-NE555P",
                    "AvailabilityInStock": "1200",
                    "LifecycleStatus": "Active",
                    "PriceBreaks": [
                        {"Quantity": 10, "Price": "0,45 €", "RawPrice": 0.45, "Currency": "EUR"},
                        {"Quantity": 1, "Price": "0,90 €", "RawPrice": 0.90, "Currency": "EUR"}
                    ]
                }]
            }
        })
    }

    #[test]
    fn selects_price_tier_for_quantity() {
        let component = Component {
            price_breaks: vec![
                PriceBreak {
                    quantity: 1,
                    price: Some(0.90),
                    currency: "EUR".into(),
                    price_text: "0,90 €".into(),
                },
                PriceBreak {
                    quantity: 10,
                    price: Some(0.45),
                    currency: "EUR".into(),
                    price_text: "0,45 €".into(),
                },
                PriceBreak {
                    quantity: 100,
                    price: Some(0.20),
                    currency: "EUR".into(),
                    price_text: "0,20 €".into(),
                },
            ],
            ..Default::default()
        };
        assert_eq!(
            unit_price_for_quantity(&component, 5),
            Some((0.90, "EUR".into()))
        );
        assert_eq!(
            unit_price_for_quantity(&component, 10),
            Some((0.45, "EUR".into()))
        );
        assert_eq!(
            unit_price_for_quantity(&component, 250),
            Some((0.20, "EUR".into()))
        );
        assert_eq!(unit_price_for_quantity(&Component::default(), 1), None);
    }

    #[test]
    fn enriches_bom_row_with_price_stock_sku_status_url_and_total() {
        let (provider, _transport, _dir) = provider_with(vec![json_response(mouser_part())]);
        let mut rows = vec![BomRow {
            references: "U1".into(),
            quantity: 10,
            value: "NE555P".into(),
            mpn: "NE555P".into(),
            footprint: "PDIP-8".into(),
            ..Default::default()
        }];
        let result = enrich_bom_rows(&provider, &mut rows).unwrap();
        assert_eq!(result.matched, 1);
        assert_eq!(result.not_found, 0);
        let row = &rows[0];
        assert_eq!(row.supplier_sku, "595-NE555P");
        assert_eq!(row.supplier_stock, Some(1200));
        assert!(row.supplier_available);
        assert_eq!(row.supplier_status, "Activo");
        assert_eq!(row.unit_price, 0.45);
        assert_eq!(row.currency, "EUR");
        assert_eq!(row.total_price, 4.5);
        assert!(row.supplier_url.contains("www.mouser.es"));
        assert_eq!(row.supplier, "Mouser");
        assert_eq!(row.manufacturer, "Texas Instruments");
        assert_eq!(row.description, "Temporizador");
    }

    #[test]
    fn reports_not_found_and_missing_credentials() {
        let (provider, _t, _d) =
            provider_with(vec![json_response(json!({"SearchResults": {"Parts": []}}))]);
        let mut rows = vec![BomRow {
            references: "R1".into(),
            quantity: 2,
            value: "100k".into(),
            mpn: "NO-EXISTE-XYZ".into(),
            ..Default::default()
        }];
        let result = enrich_bom_rows(&provider, &mut rows).unwrap();
        assert_eq!(result.matched, 0);
        assert_eq!(result.not_found, 1);
        assert!(!rows[0].supplier_available);
        assert!(rows[0].supplier_status.contains("No encontrado"));
        assert_eq!(rows[0].total_price, 0.0);

        let cfg = Config {
            mouser_api_key: String::new(),
            ..Default::default()
        };
        let provider_no_key = MouserProvider::new(cfg).with_rate_limiter(RateLimiter::disabled());
        let mut rows = vec![BomRow {
            references: "U1".into(),
            quantity: 1,
            mpn: "NE555P".into(),
            ..Default::default()
        }];
        let err = enrich_bom_rows(&provider_no_key, &mut rows).unwrap_err();
        assert!(matches!(err, KiparThubError::CredentialsMissing(_)));
        assert!(!rows[0].supplier_available);
    }
}

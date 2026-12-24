use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use serde_json::Value;
use url::Url;

use crate::error::{KiparThubError, Result};
use crate::{APP_NAME, VERSION};

const RETRYABLE_STATUS: [u16; 4] = [500, 502, 503, 504];

/// Redacta parámetros sensibles de una URL antes de mostrarla o registrarla.
pub fn redact_url(raw: &str) -> String {
    let Ok(mut url) = Url::parse(raw) else {
        return "<url no válida>".to_string();
    };
    let pairs: Vec<(String, String)> = url
        .query_pairs()
        .map(|(k, v)| {
            let lower = k.to_lowercase();
            if lower.contains("apikey")
                || lower.contains("api_key")
                || lower.contains("token")
                || lower.contains("password")
                || lower.contains("secret")
            {
                (k.into_owned(), "***".to_string())
            } else {
                (k.into_owned(), v.into_owned())
            }
        })
        .collect();
    if pairs.is_empty() {
        return url.to_string();
    }
    url.query_pairs_mut().clear().extend_pairs(pairs);
    url.to_string()
}

#[derive(Debug, Clone)]
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    pub headers: HashMap<String, String>,
    pub body: Option<Vec<u8>>,
    pub timeout: Duration,
    pub max_bytes: usize,
}

#[derive(Debug, Clone)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: HashMap<String, String>,
    pub body: Vec<u8>,
    pub url: String,
}

impl HttpResponse {
    pub fn text(&self) -> String {
        let content_type = self
            .headers
            .get("content-type")
            .map(String::as_str)
            .unwrap_or("")
            .to_lowercase();
        // Se asume UTF-8 salvo charset explícito no soportado; la API de Mouser es UTF-8/ASCII.
        let _ = content_type;
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub fn json(&self) -> Result<Value> {
        serde_json::from_slice(&self.body).map_err(|e| {
            KiparThubError::network(
                format!(
                    "La respuesta de {} no es JSON válido: {e}",
                    redact_url(&self.url)
                ),
                Some(self.status),
                Some(redact_url(&self.url)),
            )
        })
    }
}

pub trait HttpTransport: Send + Sync {
    fn request(&self, req: &HttpRequest) -> Result<HttpResponse>;
}

/// Transporte real basado en ureq + rustls.
#[derive(Debug, Default, Clone)]
pub struct UreqTransport;

impl UreqTransport {
    pub fn new() -> Self {
        Self
    }
}

impl HttpTransport for UreqTransport {
    fn request(&self, req: &HttpRequest) -> Result<HttpResponse> {
        let agent = ureq::AgentBuilder::new()
            .timeout(req.timeout)
            .user_agent(&format!("{APP_NAME}/{VERSION}"))
            .build();
        let mut request = agent.request(&req.method, &req.url);
        for (name, value) in &req.headers {
            request = request.set(name, value);
        }
        let result = match &req.body {
            Some(body) => request.send_bytes(body),
            None => request.call(),
        };
        let (status, response) = match result {
            Ok(resp) => (resp.status(), resp),
            Err(ureq::Error::Status(code, resp)) => (code, resp),
            Err(ureq::Error::Transport(err)) => {
                let safe_err = err.to_string().replace(&req.url, &redact_url(&req.url));
                return Err(KiparThubError::network(
                    format!(
                        "No se pudo conectar con {}: {safe_err}",
                        redact_url(&req.url)
                    ),
                    None,
                    Some(redact_url(&req.url)),
                ));
            }
        };
        let headers = response
            .headers_names()
            .into_iter()
            .filter_map(|name| {
                response
                    .header(&name)
                    .map(|value| (name.to_lowercase(), value.to_string()))
            })
            .collect::<HashMap<_, _>>();
        let final_url = response.get_url().to_string();
        let limit = req.max_bytes;
        let mut body = Vec::new();
        use std::io::Read;
        let mut reader = response.into_reader().take((limit + 1) as u64);
        reader.read_to_end(&mut body).map_err(|e| {
            KiparThubError::network(
                format!("Error leyendo respuesta: {e}"),
                Some(status),
                Some(redact_url(&req.url)),
            )
        })?;
        Ok(HttpResponse {
            status,
            headers,
            body,
            url: final_url,
        })
    }
}

/// Cliente HTTP con timeout, reintentos limitados, límite de tamaño,
/// cancelación cooperativa y redacción de secretos.
#[derive(Clone)]
pub struct HttpClient {
    pub transport: Arc<dyn HttpTransport>,
    pub timeout: Duration,
    pub retries: u32,
    pub retry_delay: Duration,
    pub max_bytes: usize,
    pub cancel: Option<Arc<AtomicBool>>,
}

impl std::fmt::Debug for HttpClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpClient")
            .field("timeout", &self.timeout)
            .field("retries", &self.retries)
            .field("max_bytes", &self.max_bytes)
            .finish()
    }
}

impl HttpClient {
    pub fn new(timeout: Duration, max_bytes: usize) -> Self {
        Self {
            transport: Arc::new(UreqTransport::new()),
            timeout,
            retries: 1,
            retry_delay: Duration::from_millis(250),
            max_bytes,
            cancel: None,
        }
    }

    pub fn with_transport(mut self, transport: Arc<dyn HttpTransport>) -> Self {
        self.transport = transport;
        self
    }

    pub fn with_retries(mut self, retries: u32, delay: Duration) -> Self {
        self.retries = retries;
        self.retry_delay = delay;
        self
    }

    pub fn with_cancel(mut self, cancel: Arc<AtomicBool>) -> Self {
        self.cancel = Some(cancel);
        self
    }

    fn check_cancelled(&self) -> Result<()> {
        if let Some(flag) = &self.cancel {
            if flag.load(Ordering::Relaxed) {
                return Err(KiparThubError::cancelled());
            }
        }
        Ok(())
    }

    pub fn request(
        &self,
        method: &str,
        url: &str,
        headers: HashMap<String, String>,
        data: Option<Vec<u8>>,
        max_bytes: Option<usize>,
    ) -> Result<HttpResponse> {
        let attempts = self.retries + 1;
        let limit = max_bytes.unwrap_or(self.max_bytes);
        let safe_url = redact_url(url);
        let mut last_error: Option<KiparThubError> = None;
        for attempt in 0..attempts {
            self.check_cancelled()?;
            let req = HttpRequest {
                method: method.to_string(),
                url: url.to_string(),
                headers: headers.clone(),
                body: data.clone(),
                timeout: self.timeout,
                max_bytes: limit,
            };
            let response = match self.transport.request(&req) {
                Ok(resp) => resp,
                Err(err) => {
                    let retryable = matches!(err, KiparThubError::Network { .. });
                    last_error = Some(err);
                    if retryable && attempt + 1 < attempts {
                        self.sleep_retry()?;
                        continue;
                    }
                    return Err(last_error.unwrap());
                }
            };
            if RETRYABLE_STATUS.contains(&response.status) && attempt + 1 < attempts {
                last_error = Some(KiparThubError::network(
                    format!(
                        "El servidor respondió HTTP {} en {}",
                        response.status, safe_url
                    ),
                    Some(response.status),
                    Some(safe_url.clone()),
                ));
                self.sleep_retry()?;
                continue;
            }
            if response.status >= 400 {
                let detail = if response.body.is_empty() {
                    String::new()
                } else {
                    let text = response.text();
                    format!(": {}", text.trim().chars().take(300).collect::<String>())
                };
                return Err(KiparThubError::network(
                    format!(
                        "HTTP {} al acceder a {}{}",
                        response.status, safe_url, detail
                    ),
                    Some(response.status),
                    Some(safe_url),
                ));
            }
            if limit > 0 && response.body.len() > limit {
                return Err(KiparThubError::network(
                    format!(
                        "La descarga desde {} supera el límite de {} MB",
                        safe_url,
                        limit / (1024 * 1024)
                    ),
                    Some(response.status),
                    Some(safe_url),
                ));
            }
            return Ok(response);
        }
        Err(last_error.unwrap_or_else(|| {
            KiparThubError::network("Error de red desconocido.", None, Some(safe_url))
        }))
    }

    fn sleep_retry(&self) -> Result<()> {
        if self.retry_delay.is_zero() {
            return self.check_cancelled();
        }
        thread::sleep(self.retry_delay);
        self.check_cancelled()
    }

    pub fn post_json(&self, url: &str, payload: &Value) -> Result<Value> {
        let body = serde_json::to_vec(payload).map_err(|e| {
            KiparThubError::validation(format!("No se pudo serializar la petición: {e}"))
        })?;
        let mut headers = HashMap::new();
        headers.insert("Content-Type".to_string(), "application/json".to_string());
        headers.insert("Accept".to_string(), "application/json".to_string());
        let response = self.request("POST", url, headers, Some(body), None)?;
        response.json()
    }

    pub fn get_bytes(&self, url: &str, max_bytes: Option<usize>) -> Result<HttpResponse> {
        let mut headers = HashMap::new();
        headers.insert(
            "Accept".to_string(),
            "application/pdf,application/octet-stream,*/*".to_string(),
        );
        self.request("GET", url, headers, None, max_bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_sensitive_query_parameters() {
        let redacted =
            redact_url("https://api.mouser.com/api/v1/search/partnumber?apiKey=supersecret");
        assert!(redacted.contains("apiKey=***"));
        assert!(!redacted.contains("supersecret"));
        let farnell = redact_url(
            "https://api.element14.com/catalog/products?versionNumber=1.5&callInfo.apiKey=farnellsecret",
        );
        assert!(farnell.contains("callInfo.apiKey=***"));
        assert!(!farnell.contains("farnellsecret"));
    }
}

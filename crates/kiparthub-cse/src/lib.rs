//! Integración con Component Search Engine (SamacSys) usando el mismo flujo
//! autorizado del Library Loader oficial: cuenta del usuario para descargar el
//! ZIP KiCad y búsqueda pública del catálogo.
//!
//! No se implementa scraping de la web, ni se eluden CAPTCHA/autenticación.
//! Las credenciales viajan solo en la cabecera HTTP Basic, nunca en la URL.

pub mod bom_import;

use std::path::{Path, PathBuf};

use base64::Engine;
use kiparthub_cad::archive::{read_import_paths, ArchiveLimits, BundleSummary};
use kiparthub_core::http::HttpClient;
use kiparthub_core::{KiparThubError, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const OFFICIAL_SITE_URL: &str = "https://componentsearchengine.com/";
pub const SEARCH_URL: &str = "https://eagle.componentsearchengine.com/alligatorHandler.php";
pub const DOWNLOAD_URL: &str = "https://componentsearchengine.com/ga/model.php";
/// Identificadores de herramienta KiCad usados por el Library Loader oficial
/// (`st` esquema, `lt` layout/PCB; ambos 4 para KiCad EDA).
pub const KICAD_SCHEMATIC_TOOL_ID: &str = "4";
pub const KICAD_PCB_TOOL_ID: &str = "4";

pub const LIMITATION_MESSAGE: &str =
    "Component Search Engine (SamacSys) requiere una cuenta gratuita para descargar los modelos. \
     Configura tu email y contraseña en Configuración (se guardan en el gestor de credenciales del \
     sistema o en config.json con permisos 0600). La búsqueda usa el catálogo público y la descarga \
     del ZIP KiCad usa el mismo endpoint autenticado del Library Loader oficial. \
     También puedes descargar manualmente el ZIP desde https://componentsearchengine.com/ e importarlo.";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CsePart {
    pub part_id: String,
    pub mpn: String,
    pub manufacturer: String,
    pub description: String,
    pub datasheet_url: String,
    pub package: String,
    pub has_3d_model: bool,
    pub pin_count: Option<i64>,
    pub stock: Option<i64>,
    pub quality: Option<i64>,
    pub ecad_url: String,
    pub source_url: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CseTestResult {
    pub ok: bool,
    pub message: String,
    pub part_id: String,
    pub mpn: String,
    pub downloaded_bytes: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CseDownloadResult {
    pub path: String,
    pub file_name: String,
    pub summary: BundleSummary,
}

#[derive(Debug, Clone)]
pub struct CseProvider {
    pub official_url: String,
    pub http: HttpClient,
}

impl Default for CseProvider {
    fn default() -> Self {
        Self {
            official_url: OFFICIAL_SITE_URL.to_string(),
            http: HttpClient::new(std::time::Duration::from_secs(20), 80 * 1024 * 1024),
        }
    }
}

impl CseProvider {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_http(mut self, http: HttpClient) -> Self {
        self.http = http;
        self
    }

    pub fn id(&self) -> &'static str {
        "cse"
    }

    pub fn label(&self) -> &'static str {
        "Component Search Engine (SamacSys)"
    }

    pub fn supports_search(&self) -> bool {
        true
    }

    pub fn limitation_message(&self) -> &'static str {
        LIMITATION_MESSAGE
    }

    /// Abre la web oficial en el navegador del sistema.
    pub fn open_official_site(&self) -> Result<()> {
        open_url(&self.official_url)
    }

    pub fn open_component_page(&self, _mpn: &str) -> Result<()> {
        open_url(&self.official_url)
    }

    /// Busca componentes en el catálogo público de Component Search Engine.
    pub fn search_parts(&self, query: &str) -> Result<Vec<CsePart>> {
        let query = query.trim();
        if query.chars().count() < 3 {
            return Err(KiparThubError::validation(
                "Introduce al menos 3 letras o números para buscar en Component Search Engine.",
            ));
        }
        let mut url = url::Url::parse(SEARCH_URL)
            .map_err(|e| KiparThubError::validation(format!("URL de CSE no válida: {e}")))?;
        url.query_pairs_mut()
            .append_pair("use", "EaglePlugin")
            .append_pair("detail", "0")
            .append_pair("searchString", query)
            .append_pair("offset", "0")
            .append_pair("country", "GB")
            .append_pair("language", "en")
            .append_pair("source", "63")
            .append_pair("et", "eagle")
            .append_pair("pv", "2.2");
        let mut headers = std::collections::HashMap::new();
        headers.insert("Accept".to_string(), "application/json".to_string());
        let response = self
            .http
            .request("GET", url.as_str(), headers, None, None)?;
        let data = response.json()?;
        parse_search_response(&data)
    }

    /// Compatibilidad con la interfaz común de proveedores.
    pub fn search(&self, query: &str) -> Result<Vec<kiparthub_core::models::Component>> {
        let parts = self.search_parts(query)?;
        Ok(parts
            .into_iter()
            .map(|part| component_from_cse_part(&part))
            .collect())
    }

    /// Descarga el ZIP KiCad del componente usando HTTP Basic con la cuenta CSE.
    /// Devuelve los bytes del ZIP validando que la respuesta sea realmente un ZIP.
    pub fn download_kicad_zip(
        &self,
        part_id: &str,
        email: &str,
        password: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>> {
        let part_id = part_id.trim();
        if part_id.is_empty() || !part_id.chars().all(|c| c.is_ascii_digit()) {
            return Err(KiparThubError::validation(
                "El identificador de componente de CSE no es válido.",
            ));
        }
        if email.trim().is_empty() || password.is_empty() {
            return Err(KiparThubError::CredentialsMissing(
                "Falta la cuenta de Component Search Engine. Configúrala en Configuración."
                    .to_string(),
            ));
        }
        let mut url = url::Url::parse(DOWNLOAD_URL)
            .map_err(|e| KiparThubError::validation(format!("URL de CSE no válida: {e}")))?;
        url.query_pairs_mut()
            .append_pair("st", KICAD_SCHEMATIC_TOOL_ID)
            .append_pair("lt", KICAD_PCB_TOOL_ID)
            .append_pair("partID", part_id);
        let token = base64::engine::general_purpose::STANDARD
            .encode(format!("{}:{}", email.trim(), password).as_bytes());
        let mut headers = std::collections::HashMap::new();
        headers.insert("Authorization".to_string(), format!("Basic {token}"));
        headers.insert(
            "Accept".to_string(),
            "application/zip, application/x-zip, */*".to_string(),
        );
        let response = match self
            .http
            .request("GET", url.as_str(), headers, None, Some(max_bytes))
        {
            Ok(response) => response,
            Err(KiparThubError::Network {
                status: Some(401 | 403),
                ..
            }) => {
                return Err(KiparThubError::provider(
                    "Component Search Engine rechazó las credenciales (HTTP 401/403). \
                     Comprueba tu email y contraseña en Configuración. \
                     Las credenciales solo se envían en la cabecera de autenticación.",
                ))
            }
            Err(err) => return Err(err),
        };
        if is_zip_bytes(&response.body) {
            return Ok(response.body);
        }
        let text = response.text();
        let trimmed = text.trim();
        if trimmed.starts_with("Error: This part ID is not released") {
            return Err(KiparThubError::provider(
                "Component Search Engine indica que este componente aún no está publicado.",
            ));
        }
        if trimmed.contains("Data entry for this part ID is not yet complete") {
            return Err(KiparThubError::provider(
                "Component Search Engine indica que los datos de este componente aún están incompletos.",
            ));
        }
        let content_type = response
            .headers
            .get("content-type")
            .map(String::as_str)
            .unwrap_or("desconocido");
        let detail: String = trimmed.chars().take(200).collect();
        Err(KiparThubError::provider(format!(
            "Component Search Engine no devolvió un ZIP KiCad (tipo de contenido: {content_type}){}",
            if detail.is_empty() {
                String::new()
            } else {
                format!(": {detail}")
            }
        )))
    }

    /// Descarga un ZIP KiCad autenticado y lo guarda en la carpeta de datos de la
    /// aplicación, clasificándolo con el importador seguro.
    pub fn download_to_file(
        &self,
        part_id: &str,
        mpn: &str,
        email: &str,
        password: &str,
        destination_dir: &Path,
        max_bytes: usize,
    ) -> Result<CseDownloadResult> {
        let bytes = self.download_kicad_zip(part_id, email, password, max_bytes)?;
        let safe_mpn: String = mpn
            .trim()
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | '+') {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let safe_mpn = safe_mpn.trim_matches(|c| c == '.' || c == '_');
        let stem = if safe_mpn.is_empty() {
            format!("LIB_CSE_{part_id}")
        } else {
            format!("LIB_{safe_mpn}")
        };
        std::fs::create_dir_all(destination_dir)?;
        let path: PathBuf = destination_dir.join(format!("{stem}.zip"));
        let tmp = destination_dir.join(format!("{stem}.zip.tecnokey.tmp"));
        std::fs::write(&tmp, &bytes)?;
        std::fs::rename(&tmp, &path)?;
        let bundle = read_import_paths(std::slice::from_ref(&path), &ArchiveLimits::default())?;
        Ok(CseDownloadResult {
            path: path.to_string_lossy().to_string(),
            file_name: path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string(),
            summary: bundle.summary(),
        })
    }

    /// Comprueba la cuenta descargando un componente pequeño de prueba.
    pub fn test_credentials(
        &self,
        email: &str,
        password: &str,
        max_bytes: usize,
    ) -> Result<CseTestResult> {
        let parts = self.search_parts("2N7002P")?;
        let part = parts
            .into_iter()
            .find(|p| !p.part_id.is_empty())
            .ok_or_else(|| {
                KiparThubError::provider(
                    "No se encontró un componente de prueba en Component Search Engine.",
                )
            })?;
        let bytes = self.download_kicad_zip(&part.part_id, email, password, max_bytes)?;
        Ok(CseTestResult {
            ok: true,
            message: format!(
                "Conexión correcta con Component Search Engine. Se descargó el ZIP KiCad de {} ({} bytes) y se validó como ZIP.",
                part.mpn,
                bytes.len()
            ),
            part_id: part.part_id,
            mpn: part.mpn,
            downloaded_bytes: bytes.len(),
        })
    }

    /// Clasifica un ZIP o archivos descargados por el usuario (solo lectura).
    pub fn classify_download(&self, paths: &[PathBuf]) -> Result<BundleSummary> {
        let bundle = read_import_paths(paths, &ArchiveLimits::default())?;
        Ok(bundle.summary())
    }

    pub fn is_compatible_zip(&self, path: &Path) -> bool {
        kiparthub_cad::downloads::zip_looks_compatible(path)
    }
}

fn value_to_string(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

fn value_to_i64(value: Option<&Value>) -> Option<i64> {
    match value {
        Some(Value::Number(n)) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Some(Value::String(s)) => s.trim().parse::<i64>().ok().or_else(|| {
            let digits: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
            digits.parse::<i64>().ok()
        }),
        _ => None,
    }
}

fn parse_search_response(data: &Value) -> Result<Vec<CsePart>> {
    let parts = data
        .get("parts")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::new();
    for part in parts {
        let Some(obj) = part.as_object() else {
            continue;
        };
        let part_id = value_to_string(obj.get("PartID"));
        if part_id.is_empty() {
            continue;
        }
        let mpn = value_to_string(obj.get("PartNo"));
        let has3d = value_to_string(obj.get("Has3D")).to_uppercase();
        out.push(CsePart {
            part_id: part_id.clone(),
            mpn,
            manufacturer: value_to_string(obj.get("Manuf")),
            description: value_to_string(obj.get("Desc")),
            datasheet_url: value_to_string(obj.get("Datasheet")),
            package: value_to_string(obj.get("Package")),
            has_3d_model: has3d == "Y" || has3d == "E",
            pin_count: value_to_i64(obj.get("PinCount")).filter(|v| *v >= 0),
            stock: value_to_i64(obj.get("Stock")).filter(|v| *v >= 0),
            quality: value_to_i64(obj.get("Quality")).filter(|v| *v >= 0),
            ecad_url: value_to_string(obj.get("ECAD_M")),
            source_url: format!("https://componentsearchengine.com/part.php?partID={part_id}"),
        });
    }
    Ok(out)
}

/// Convierte un resultado CSE en el modelo Component compartido por la app.
pub fn component_from_cse_part(part: &CsePart) -> kiparthub_core::models::Component {
    use kiparthub_core::models::{Component, LifecycleStatus};
    Component {
        provider: "cse".to_string(),
        provider_label: "Component Search Engine (SamacSys)".to_string(),
        mpn: part.mpn.clone(),
        manufacturer: part.manufacturer.clone(),
        description: part.description.clone(),
        datasheet_url: part.datasheet_url.clone(),
        purchase_url: String::new(),
        provider_part_number: part.part_id.clone(),
        lifecycle: LifecycleStatus::Unknown,
        lifecycle_raw: "Desconocido".to_string(),
        lifecycle_source: "Catálogo de Component Search Engine (sin verificación de ciclo de vida)"
            .to_string(),
        lifecycle_verified_at: String::new(),
        lifecycle_notes:
            "Estado comercial desconocido; el catálogo CSE no aporta estado de ciclo de vida. \
                          Verifica el estado en el fabricante/Mouser antes de importar."
                .to_string(),
        stock: part.stock,
        package: part.package.clone(),
        has_symbol: true,
        has_footprint: true,
        has_3d_model: part.has_3d_model,
        source_url: part.source_url.clone(),
        license_note:
            "Modelo descargado de Component Search Engine/SamacSys con la cuenta del usuario. \
                       Revisa los términos y la licencia del fabricante antes de distribuir."
                .to_string(),
        ..Default::default()
    }
}

pub fn is_zip_bytes(data: &[u8]) -> bool {
    data.starts_with(b"PK\x03\x04")
        || data.starts_with(b"PK\x05\x06")
        || data.starts_with(b"PK\x07\x08")
}

pub fn open_url(url: &str) -> Result<()> {
    open::that(url).map_err(|e| {
        KiparThubError::Config(format!("No se pudo abrir el navegador para {url}: {e}"))
    })
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CseInfo {
    pub official_url: String,
    pub limitation: String,
    pub authorized_api: bool,
    pub library_loader: String,
}

pub fn info() -> CseInfo {
    CseInfo {
        official_url: OFFICIAL_SITE_URL.to_string(),
        limitation: LIMITATION_MESSAGE.to_string(),
        authorized_api: false,
        library_loader: "Integración mediante el flujo del Library Loader oficial (HTTP Basic y ZIP KiCad st=4/lt=4); \
                         requiere una cuenta CSE válida y aceptar sus términos. Si el servicio cambia, \
                         puedes seguir usando la importación manual del ZIP."
            .to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kiparthub_core::http::{HttpRequest, HttpResponse, HttpTransport};
    use std::collections::{HashMap, VecDeque};
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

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

    fn provider_with(responses: Vec<Result<HttpResponse>>) -> (CseProvider, Arc<MockTransport>) {
        let transport = MockTransport::new(responses);
        let http = HttpClient::new(Duration::from_secs(2), 1024 * 1024)
            .with_transport(transport.clone())
            .with_retries(0, Duration::ZERO);
        (CseProvider::new().with_http(http), transport)
    }

    fn json_response(value: Value) -> Result<HttpResponse> {
        Ok(HttpResponse {
            status: 200,
            headers: HashMap::from([("content-type".to_string(), "application/json".to_string())]),
            body: serde_json::to_vec(&value).unwrap(),
            url: SEARCH_URL.to_string(),
        })
    }

    fn sample_search() -> Value {
        serde_json::json!({
            "partCount": 0,
            "parts": [{
                "PartID": 423264,
                "PartNo": "2N7002P",
                "Manuf": "Nexperia",
                "Desc": "MOSFET N-Channel",
                "Datasheet": "https://example.test/2N7002P.pdf",
                "ECAD_M": "https://componentsearchengine.com/model.php?partID=423264",
                "Has3D": "Y",
                "Package": "SOT-23",
                "PinCount": 3,
                "Stock": 100,
                "Quality": 1
            }]
        })
    }

    #[test]
    fn search_uses_public_endpoint_and_parses_parts() {
        let (provider, transport) = provider_with(vec![json_response(sample_search())]);
        let parts = provider.search_parts("2N7002P").unwrap();
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].part_id, "423264");
        assert_eq!(parts[0].mpn, "2N7002P");
        assert_eq!(parts[0].manufacturer, "Nexperia");
        assert!(parts[0].has_3d_model);
        assert_eq!(parts[0].package, "SOT-23");
        let req = &transport.requests()[0];
        assert!(req.url.starts_with(SEARCH_URL));
        assert!(req.url.contains("searchString=2N7002P"));
        assert!(!req.url.contains("password"));
    }

    #[test]
    fn search_rejects_short_query_in_spanish() {
        let (provider, _t) = provider_with(vec![]);
        let err = provider.search_parts("ab").unwrap_err();
        assert!(err.to_string().contains("al menos 3"));
        assert!(matches!(err, KiparThubError::Validation(_)));
    }

    #[test]
    fn download_uses_basic_auth_header_and_kicad_ids_without_url_secrets() {
        let zip = b"PK\x03\x04fake-zip-content".to_vec();
        let (provider, transport) = provider_with(vec![Ok(HttpResponse {
            status: 200,
            headers: HashMap::from([("content-type".to_string(), "application/zip".to_string())]),
            body: zip.clone(),
            url: DOWNLOAD_URL.to_string(),
        })]);
        let bytes = provider
            .download_kicad_zip("423264", "user@example.com", "s3cr3t pass", 1024 * 1024)
            .unwrap();
        assert_eq!(bytes, zip);
        let req = &transport.requests()[0];
        assert!(req.url.contains("st=4"));
        assert!(req.url.contains("lt=4"));
        assert!(req.url.contains("partID=423264"));
        assert!(!req.url.contains("user@example.com"));
        assert!(!req.url.contains("s3cr3t"));
        let expected = format!(
            "Basic {}",
            base64::engine::general_purpose::STANDARD.encode("user@example.com:s3cr3t pass")
        );
        assert_eq!(req.headers.get("Authorization").unwrap(), &expected);
    }

    #[test]
    fn download_maps_unauthorized_and_error_body() {
        let (provider, _t) = provider_with(vec![Err(KiparThubError::network(
            "HTTP 401",
            Some(401),
            Some(DOWNLOAD_URL.to_string()),
        ))]);
        let err = provider
            .download_kicad_zip("423264", "user@example.com", "bad", 1024)
            .unwrap_err();
        assert!(err.to_string().contains("rechazó las credenciales"));
        assert!(!err.to_string().contains("bad"));

        let (provider, _t) = provider_with(vec![Ok(HttpResponse {
            status: 200,
            headers: HashMap::from([("content-type".to_string(), "text/html".to_string())]),
            body: b"Error: This part ID is not released".to_vec(),
            url: DOWNLOAD_URL.to_string(),
        })]);
        let err = provider
            .download_kicad_zip("423264", "user@example.com", "ok", 1024)
            .unwrap_err();
        assert!(err.to_string().contains("aún no está publicado"));
    }

    #[test]
    fn download_rejects_invalid_part_id_and_non_zip_html() {
        let (provider, _t) = provider_with(vec![Ok(HttpResponse {
            status: 200,
            headers: HashMap::new(),
            body: b"<html>login</html>".to_vec(),
            url: DOWNLOAD_URL.to_string(),
        })]);
        assert!(provider
            .download_kicad_zip("abc", "u@e.com", "p", 1024)
            .is_err());
        let err = provider
            .download_kicad_zip("423264", "u@e.com", "p", 1024)
            .unwrap_err();
        assert!(err.to_string().contains("no devolvió un ZIP KiCad"));
    }

    #[test]
    fn test_credentials_searches_then_downloads_zip() {
        let zip = b"PK\x03\x04zip".to_vec();
        let (provider, transport) = provider_with(vec![
            json_response(sample_search()),
            Ok(HttpResponse {
                status: 200,
                headers: HashMap::new(),
                body: zip.clone(),
                url: DOWNLOAD_URL.to_string(),
            }),
        ]);
        let result = provider
            .test_credentials("user@example.com", "pass", 1024 * 1024)
            .unwrap();
        assert!(result.ok);
        assert_eq!(result.part_id, "423264");
        assert_eq!(result.downloaded_bytes, zip.len());
        assert_eq!(transport.requests().len(), 2);
    }

    #[test]
    fn cse_info_states_manual_fallback_and_auth_flow() {
        let info = info();
        assert!(!info.authorized_api);
        assert!(info.limitation.contains("cuenta gratuita"));
        assert!(info.library_loader.contains("HTTP Basic"));
    }
}

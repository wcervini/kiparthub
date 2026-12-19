# Proveedores e interfaces oficiales

Fecha de verificación: **2026-12-19**.

## KiCad

- **Versión estable verificada:** KiCad **10.0.9** (`kicad-cli 10.0.9`).
- KiparThub Desktop **no es un plugin de KiCad**: gestiona directamente los archivos del proyecto
  (`.kicad_sym`, `.kicad_mod`, `sym-lib-table`, `fp-lib-table`, `AGENTS.md`, datasheets, modelos
  3D y manifiesto) y usa `kicad-cli`/`kicad` solo cuando están instalados para validar o abrir.
- Formatos usados y comprobados: `.kicad_sym` (`kicad_symbol_lib`, versión 20251024),
  `.kicad_mod` (`footprint`), `sym-lib-table`/`fp-lib-table` versión 7, variable `${KIPRJMOD}`.
- `kicad-cli 10.0.9` permite validar símbolos y huellas (`sym export svg`, `fp export svg`),
  exportar esquemáticos y renderizar la placa en 3D. KiparThub no modifica automáticamente
  `.kicad_sch` ni `.kicad_pcb`.
- El visor 3D/placa se abre en KiCad cuando el ejecutable está en `PATH`; no se exige KiCad
  para buscar, catalogar ni importar archivos.

## Mouser

- **Documentación oficial:** Swagger V2 `https://api.mouser.com/api/docs/V2` y V1
  `https://api.mouser.com/api/docs/V1`; solicitud de clave: `https://www.mouser.com/api-search/`.
- **Autenticación:** clave de Search API como parámetro `apiKey` en la URL. KiparThub la redacta
  como `apiKey=***` en errores/mensajes; se guarda cifrada (AES-256-GCM) en la tabla SQLite global
  `app_credentials` y se sincroniza con el proveedor Mouser, nunca en caché, proyectos ni logs.
- **Endpoints implementados en `kiparthub-mouser`:**
  - `POST /api/v2/search/keywordandmanufacturer?apiKey=...` con
    `SearchByKeywordMfrNameRequest { keyword, manufacturerName, records, pageNumber, searchOptions }`.
  - `POST /api/v2/search/partnumberandmanufacturer?apiKey=...` con `SearchByPartMfrNameRequest`.
  - `POST /api/v1/search/partnumber?apiKey=...` con `SearchByPartRequest`.
  - `POST /api/v1/search/keyword?apiKey=...` con `SearchByKeywordRequest`.
- **Límites publicados:** máximo 50 resultados por llamada, 30 llamadas/minuto y 1000/día.
  El cliente limita a 50 por llamada, impone un limitador deslizante de 30/min (omitido en
  pruebas) y cachea por consulta sin incluir la clave.
- **Campos consumidos:** `ManufacturerPartNumber`, `MouserPartNumber`, `Manufacturer`,
  `ActualMfrName`, `Description`, `DataSheetUrl`, `ProductDetailUrl`, `ImagePath`,
  `Availability`, `AvailabilityInStock`, `LifecycleStatus`, `IsDiscontinued`,
  `SuggestedReplacement`, `InfoMessages`, `PriceBreaks` (`Quantity`, `Price`, `RawPrice`,
  `Currency`), `ProductAttributes`, `Category`/`MouserProductCategory`, `LeadTime`,
  `ROHSStatus`, `FactoryStock`. No se inventan campos.
- **Peculiaridades:** precios y stock pueden llegar como cadenas; `IsDiscontinued` es
  `"true"`/`"false"`; errores de negocio pueden llegar con HTTP 200 y `Errors[]` (por ejemplo
  `Invalid unique identifier` en `API Key` o fabricante requerido). El estado vacío se trata
  como `unknown` y nunca se deduce del stock.
- **Límite clave:** la Search API **no entrega símbolos, huellas ni modelos 3D**. La aplicación
  importa metadatos y datasheet y permite adjuntar un ZIP KiCad de CSE/SamacSys o archivos
  autorizados.
- **Verificación real:** búsquedas `NE555P` y `LM358` con la clave disponible del usuario
  devolvieron resultados reales (stock, precios EUR, enlaces y estados variables); la importación
  de metadatos de `LM358` creó tablas, manifiesto y `AGENTS.md`. La descarga del datasheet de
  Mouser devolvió un cuerpo no PDF, que KiparThub rechazó por firma inválida conservando la URL
  original para reintentar.

## Farnell / Newark / element14 (Product Search API v1.5)

- **Documentación revisada:** portal oficial `https://partner.element14.com/docs` (Product Search
  API REST, grupos de respuesta y parámetros). Fecha: **2026-12-19**.
- **Endpoint:** `GET https://api.element14.com/catalog/products` con
  `versionNumber=1.5`, `term=any:<consulta>`, `storeInfo.id=<tienda>`,
  `resultsSettings.offset=0`, `resultsSettings.numberOfResults=15`,
  `resultsSettings.refinements.filters=`, `resultsSettings.responseGroup=large`,
  `callInfo.responseDataFormat=JSON` y `callInfo.apiKey=<API key>`.
- **Configuración en KiparThub:** proveedor `farnell` (migración SQLite 5 siembra `Farnell` con URL
  base `https://api.element14.com` y tienda por defecto `es.farnell.com`). Guardar la **API Key**
  en `api_key` (`callInfo.apiKey`; se admite `password` como respaldo) y el **storeInfo.id** en
  `username` (`es.farnell.com`, `uk.farnell.com`, `de.farnell.com`, `www.newark.com`,
  `au.element14.com`, etc.). La API key se redacta como `callInfo.apiKey=***` en URLs/errores.
- **Campos parseados de `keywordSearchReturn.products[]`:** `translatedManufacturerPartNumber`,
  `brandName`/`vendorName`, `displayName` o `productOverview.description`, `sku`,
  `datasheets[].url`, `productURL`, `prices[]` (`from`/`cost`, eligiendo la escala de menor
  cantidad), `inv` o `stock.level`, y `releaseStatusCode`/`productStatus` para el estado comercial.
  La moneda se deduce de la tienda (`EUR` por defecto/Farnell España, `GBP` para UK/CPC, etc.).
- **Límite:** la API proporciona metadatos, precios, stock y datasheet; no entrega símbolos,
  huellas ni modelos 3D. Los resultados importan metadatos y datasheet disponible.
- **Verificación:** pruebas unitarias con HTTP simulado (parámetros v1.5, redacción de API key,
  mapeo de producto/precio/stock/estado y error claro sin credenciales). **No se ejecutó una
  búsqueda real contra Farnell** en esta sesión porque no se dispuso de una API key; el usuario
  debe guardarla en Proveedores y probar la búsqueda real.

## DigiKey (Product Information V4)

- **Documentación revisada:** portal oficial `https://developer.digikey.com/products/product-information-v4/productsearch`
  (páginas de ProductSearch/KeywordSearch) y flujo OAuth2 de DigiKey API. Fecha: **2026-12-18**.
- **Autenticación:** OAuth2 `client_credentials`:
  - Token: `POST https://api.digikey.com/v1/oauth2/token` con cuerpo
    `application/x-www-form-urlencoded` (`grant_type=client_credentials`, `client_id`,
    `client_secret`); nunca se envían credenciales en la URL.
  - Búsqueda: `POST https://api.digikey.com/products/v4/search/keyword` con cabeceras
    `Authorization: Bearer <access_token>`, `X-DIGIKEY-Client-Id: <client_id>`,
    `X-DIGIKEY-Locale-Site: ES`, `X-DIGIKEY-Locale-Language: es`,
    `X-DIGIKEY-Locale-Currency: EUR` y cuerpo JSON
    `{ "Keywords": "...", "Limit": 15, "Offset": 0 }`.
- **Configuración en KiparThub:** tipo de proveedor `digikey` (se siembra en SQLite con la
  migración 3). Guardar **Client ID** en `username` y **Client Secret** en `password` (si
  `password` está vacío se usa `api_key` como respaldo). La URL base por defecto es
  `https://api.digikey.com`. La interfaz muestra un aviso con esta correspondencia.
- **Campos parseados de `Products[]`:** `ManufacturerProductNumber`, `Manufacturer.Name`,
  `Description.ProductDescription/DetailedDescription`, `DatasheetUrl` (o `Media` de tipo
  Datasheet), `ProductUrl`, `ProductStatus.Status`, y de `ProductVariations[]`:
  `DigiKeyProductNumber`, `QuantityAvailable`, `StandardPricing[]`
  (`BreakQuantity`, `UnitPrice`, `Currency`), `ProductStatus.Status` y `Media`. Se elige la
  variación con mejor puntuación (precio/escala de cantidad 1, stock y estado) y la escala de
  cantidad 1 o la más cercana. Las capacidades (huella/3D/pinout) solo se marcan si el proveedor
  las declara y hay `Media` del tipo correspondiente; por defecto DigiKey solo declara datasheet.
- **Verificación:** pruebas unitarias con transporte HTTP simulado (token, cabeceras, cuerpo de
  búsqueda, mapeo de producto, error claro sin credenciales). **No se ejecutó una búsqueda real
  contra DigiKey** en esta sesión porque no se dispuso de Client ID/Client Secret; el usuario debe
  guardar sus credenciales en la pestaña **Proveedores** y comprobar la búsqueda real.

## Component Search Engine / SamacSys (Supplyframe)

- **Sitio oficial:** `https://componentsearchengine.com/`; Library Loader y guía KiCad en
  `https://componentsearchengine.com/learn-more` / `https://www.samacsys.com/kicad`.
- **Hallazgos:** requiere registro/inicio de sesión para descargar modelos; no se encontró
  documentación pública abierta de una API REST de búsqueda/descarga para plugins de terceros.
  Las referencias a `componentsearchengine.com/api/api.php` no son accesibles públicamente
  (403/Cloudflare) y no tienen esquema público verificable.
- **Integración implementada en `kiparthub-cse` (sin scraping ni evasión de autenticación):**
  - Búsqueda pública del catálogo usada por el plugin oficial:
    `https://eagle.componentsearchengine.com/alligatorHandler.php?use=EaglePlugin&detail=0&searchString=…`
    (devuelve `parts[]` con `PartID`, `PartNo`, `Manuf`, `Desc`, `Datasheet`, `ECAD_M`, `Has3D`,
    `Package`, `PinCount`, `Stock`, `Quality`, etc.; comprobada en vivo con `2N7002P`).
  - Descarga KiCad con la cuenta del usuario mediante HTTP Basic (email/contraseña), usando el
    mismo endpoint/identificadores que el Library Loader 2.50 oficial:
    `https://componentsearchengine.com/ga/model.php?st=4&lt=4&partID=<PartID>` (en el instalador
    oficial, la fila `KiCAD EDA` de `getSchPcbToolIds` asigna `st=4` y `lt=4`; responde
    `application/zip` con `LIB_<MPN>.zip`). La contraseña viaja solo en la cabecera
    `Authorization: Basic`, nunca en la URL. No se ha dispuesto de una cuenta real en la sesión de
    verificación: la respuesta 401/403 y el flujo se validaron en vivo con credenciales ficticias y
    con transporte simulado; el éxito autenticado debe confirmarlo el usuario con **Probar conexión**.
  - Si la cuenta o el endpoint fallan, siguen disponibles la importación manual del ZIP y la
    vigilancia opcional de Descargas (desactivada por defecto, dos sondeos estables + confirmación).
- **Conversión KiCad 5:** las huellas legacy `(module ...)` se convierten automáticamente con
  `kicad-cli fp upgrade` (salida en directorio nuevo) o, sin `kicad-cli`, reescribiendo la cabecera
  a `(footprint ...)`; los `.lib` legados usan `kicad-cli sym upgrade`. Los PDF de instrucciones
  (`How_To_Use_Models.pdf`) se omiten como datasheet.
- **Formatos comprobados con fixtures y ZIP real `LIB_2N7002P.zip`:** `.kicad_sym`, `.kicad_mod`
  legacy, `.step`/`.stp`/`.wrl`, `.pdf`, `LICENSE.txt`; los ZIP se validan contra traversal, rutas
  absolutas, symlinks, límites de tamaño y ratios de compresión anómalos.

## Licencias

- El código de KiparThub Desktop es MIT (ver `LICENSE`).
- Los recursos de ejemplo derivados de KiCad Libraries (huella SOT-223 y modelo STEP) son
  CC-BY-SA 4.0 con atribución en el manifiesto y `AGENTS.md` del proyecto de ejemplo; el símbolo
  y el PDF de ejemplo son sintéticos.
- Los modelos descargados manualmente son responsabilidad del usuario; KiparThub registra la nota
  de licencia y exige confirmación explícita si detecta frases restrictivas habituales.

# Changelog

## [Unreleased]

### Nuevas funcionalidades

**Firma "solo membrete" (Numerador de resoluciones)**
- `sign_document` (WS y `POST /api/sign`) acepta `membrete_solo: true` junto con
  `nombre_doc` y `lugar_y_fecha`. La apariencia visible de la firma es
  ÚNICAMENTE esas dos líneas (número del documento + lugar/fecha), sin logo ni
  bloque "Firmado digitalmente por…". El dibujo reutiliza el renderer de
  raw-ops de `MembreteStamp` (probado), con una bandera que omite el logo y el
  bloque de firma.
- Sigue siendo una **firma PAdES real e incremental**: no invalida las
  firmas / vistos buenos previos del documento.
- Es **ubicable** con `stamp_x` / `stamp_y` y respeta `page_mode` (como una
  firma avanzada). Prefijo de campo de firma: `NumeracionDigital`.
- `health_check` ahora devuelve `features: ["membrete_solo"]` para que el SGD
  pueda verificar si el agente instalado soporta esta operación.

**Visto Bueno en slot fijo por orden (`vb_orden`)**
- `sign_document` (WS y `POST /api/sign`) acepta `vb_orden` (1-based): la
  posición del revisor en la lista de V°B° del documento. Con posición por
  defecto (`stamp_x = stamp_y = 0`), el sello VB va a un slot fijo según ese
  orden (slot 1 abajo, los siguientes hacia arriba) en vez de apilarse sobre el
  VB más alto existente. Así los revisores pueden visar en cualquier orden sin
  que los sellos se superpongan ni cambien de lugar.
- `vb_orden = 0` (o ausente) o una posición elegida a mano mantienen el
  comportamiento anterior (apilado dinámico).
- `health_check` agrega `"vb_orden"` a `features`.

### Correcciones

**El texto del sello V°B° salía encogido (~0.47×) en algunas PCs**
- El ancho de la caja del VB se medía con `LiberationSans-Regular.ttf` desde la
  carpeta de instalación; si no estaba, PIL caía en silencio a su fuente por
  defecto (≈ la mitad de ancho) y pyhanko encogía el texto para que entre.
- `get_font_path()` ahora busca también en los assets embebidos del `.exe` y en
  `configs/assets` del repo.
- El ancho del VB nunca queda por debajo de la estimación que usa pyhanko al
  maquetar (0.55 × tamaño × caracteres); sin fuente se estima por caracteres
  (0.6) en vez de usar `load_default()`, y se registra un warning.

> La versión del proyecto se mantiene en `1.1.8` a propósito; se bumpéa a mano.

## [1.1.0] — 2026-06-03

### Nuevas funcionalidades

**Modo API REST (FastAPI)**
- Nuevo comando `tramitedoc-agent api` que levanta un servidor HTTP en lugar del WebSocket.
- Endpoints: `POST /api/sign`, `POST /api/sign/membrete`, `GET /api/health`.
- Autenticación por API Key (header `X-API-Key`) con almacenamiento en PostgreSQL.
- Integración con Zitadel JWT para validación de identidad.
- Comandos CLI adicionales: `create-key --name`, `list-keys`, `migrate`.
- Soporte Docker completo: `Dockerfile`, `compose.yml`, migraciones SQL automáticas.

**Firma con PFX remoto**
- Los payloads de `sign_document` y `sign_membrete_document` aceptan `pfx_url` (URL http/https de un archivo `.pfx`) y `pfx_password` como alternativa al certificado nativo.
- Soporte RSA (PKCS#1 v1.5) y ECDSA.

**Cumplimiento normativo IOFE**
- **PAdES:** las firmas PDF usan subfilter `ETSI.CAdES.detached` en lugar de `adbe.pkcs7.detached`, cumpliendo el estándar PAdES exigido por INDECOPI.
- **TSA / Sello de Tiempo:** nuevo campo `tsa_url` en el payload de firma. Si se provee, instancia un `HTTPTimeStamper` RFC 3161 y habilita el embed de OCSP/CRL (`embed_validation_info`).
- **Validación TSL INDECOPI:** `list_certificates` en Windows descarga y parsea la TSL vigente (`http://iofe.indecopi.gob.pe/TSL/tsl-pe.xml`). Solo se listan certificados cuyo emisor figure como CA acreditada. La comparación usa tres niveles: DER bytes → RFC 4514 string → atributo `O=` (para CAs legacy como `ECEP-RENIEC`). La TSL se cachea 24 h en memoria.
- **`tsl_url` configurable:** inyectable desde `config.json`, variable de entorno `TSL_URL` o el default baked-in. Propagado por toda la cadena de llamadas.

**Logo institucional configurable**
- Nuevo campo `logo_url` en `Config`. Si el payload no trae `logo_url` ni `logo_path` y los assets locales no están disponibles, se usa este valor como fallback. Configurable en `config.json` o env var `LOGO_URL`.

### Correcciones

- **Excepciones de hardware en caliente:** `card.transmit()` en `_compute_signature` captura desconexiones del token y lanza `RuntimeError("Token desconectado durante la firma")` en lugar de dejar escapar excepciones raw de pyscard. `sign_hash_native` normaliza cualquier excepción no-`RuntimeError` restante.
- **Filtro de certificados Windows:** `_is_signature_cert` reemplaza la detección por convención de nombres RENIEC (`FAU`/`FIR`/`SOFT`) por validación de `BasicConstraints.ca` y `KeyUsage` (`nonRepudiation`/`digitalSignature`), aceptando certificados de cualquier CA acreditada.
- **Parse DER DNIe V2:** `_parse_cert_bytes` intenta `trim_to_valid_der` antes del extractor manual, eliminando el warning `ExtraData` al leer el certificado de la tarjeta.
- **Logging de diagnóstico en `list_certificates` Windows:** cada certificado rechazado indica el motivo (`[TSL skip]` o `[SIG skip]`) y un resumen de totales al final.

### Configuración

Nuevos campos en `config.json` (modo WebSocket):
```json
{
  "tsl_url": "http://iofe.indecopi.gob.pe/TSL/tsl-pe.xml",
  "logo_url": ""
}
```

Nuevas variables de entorno (modo API/Docker):
```
TSL_URL=http://iofe.indecopi.gob.pe/TSL/tsl-pe.xml
DATABASE_URL=postgresql://...
ZITADEL_ISSUER=https://...
ZITADEL_CLIENT_ID=...
ZITADEL_PROJECT_ID=...
```

---

## [1.0.1] — 2026-05-08

### Correcciones

- `read_file`: el parámetro `subfolder` ahora se respeta correctamente. Antes, al omitir `year`, la acción ignoraba `subfolder` y usaba el año actual como ruta, impidiendo leer archivos en carpetas como `TEMP`.

---

## [1.0.0] — 2026-05-06

Primera versión estable del agente Python, reemplazo completo del agente Go original del SGD GORE Ayacucho.

### Nuevas funcionalidades

**Firma digital**
- `sign_document`: firma PDF con stamp vectorial (Helvetica Type1, logo PNG de alta resolución). Soporta firma normal y visto bueno.
- `sign_membrete_document`: firma con stamp transparente de ancho completo estilo membrete (logo + datos del firmante arriba a la derecha, lugar/fecha y nombre del documento a la izquierda).
- Stamp de firma normal: logo izquierdo + texto derecho, posición configurable (default: esquina superior derecha).
- Stamp de visto bueno: logo arriba + texto abajo, posición default esquina inferior izquierda, **apilamiento automático** de múltiples VB (+5pt de gap vertical).
- Todos los archivos firmados usan sufijo `[F]` en el nombre.
- Nombres de campos PDF estandarizados: `FirmaDigital1, 2, ...` y `VistoDigital1, 2, ...`

**Validación y lectura de firmas**
- `list_document_signatures`: lista todas las firmas con nombre limpio del firmante, DNI, motivo, fecha, bounding box y detección `is_visto_bueno`.
- `validate_document`: valida criptográficamente cada firma (integridad de byte range + validación de firma PKI).
- Extracción de DNI compatible con certs RENIEC tipo FIR/AUT (DNI en CN) y FAU (DNI en `Serial Number: PNOPE-XXXXXXXX`).
- Detección de visto bueno por nombre de campo (`VistoDigital*`, `VistoBueno*`) o por posición en la página.

**Compatibilidad con SGD legacy**
- Compatible con documentos firmados por el firmador legacy del SGD (campos `VistoDigital*`).
- Apila nuevos vistos buenos correctamente sobre firmas legacy.

**Certificados**
- `list_certificates`: lista certificados del almacén nativo (Windows CNG) o DNIe/PKCS#11 (macOS/Linux). Soporte DNIe v3 con CAN.
- `certificate_details`: detalles técnicos de un certificado.

**Operaciones de archivos**
- `download_and_open`: descarga y abre un archivo con el visor del SO.
- `open_base64_doc`: guarda un archivo desde base64 y lo abre.
- `read_file`: lee un archivo guardado localmente y lo devuelve en base64.
- `download_to_temp`: descarga a carpeta TEMP sin abrir.
- `open_folder`: abre una carpeta en el explorador de archivos.
- `convert_to_pdf`: convierte DOCX a PDF via LibreOffice o Microsoft Word COM (Windows). Fallback a PDF existente si la conversión falla.

**Sistema**
- `health_check`: estado del agente (versión, plataforma, ruta de documentos).
- `list_sign_apps`: detecta aplicaciones de firma instaladas.
- Limpieza automática de carpeta TEMP (cron diario configurable, default 02:00).
- Estructura de carpetas por año creada automáticamente.

### Detalles técnicos

- **Protocolo:** WebSocket texto plano, mensajes JSON.
- **Puerto:** 8765 (configurable).
- **Motor de firma:** pyHanko con Helvetica Type1 vectorial (sin dependencia de fuentes externas para el stamp).
- **Parche XMP:** manejo robusto de PDFs con metadata XMP malformada (común en PDFs de LibreOffice/Office).
- **Plataformas:** Windows, macOS, Linux.
- **Python:** ≥ 3.11.

### Dependencias principales

| Paquete | Versión mínima | Uso |
|---------|---------------|-----|
| `websockets` | 14.0 | Servidor WebSocket |
| `pyhanko` | 0.25.0 | Firma PDF y validación PKI |
| `cryptography` | 42.0 | Manejo de certificados X.509 |
| `Pillow` | 10.0 | Procesamiento de imágenes (logo) |
| `pyscard` | 2.0.4 | Acceso a tarjeta DNIe (Unix) |
| `apscheduler` | 3.10 | Scheduler limpieza TEMP |
| `comtypes` | 1.4.16 | Conversión Word→PDF (Windows) |

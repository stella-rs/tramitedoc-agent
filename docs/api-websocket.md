# Tramitedoc Agent — API WebSocket

Versión: `1.0.1`

El agente expone un servidor WebSocket en `ws://localhost:8765` (puerto configurable).

## Protocolo

Todas las comunicaciones son mensajes JSON de texto plano.

**Request:**
```json
{ "action": "nombre_del_comando", ...campos_planos }
```

**Response exitosa:**
```json
{ "status": "success", "action": "nombre_del_comando", ...campos_de_respuesta }
```

**Response de error:**
```json
{ "status": "error", "error": "tipo_error", "message": "descripción" }
```

---

## Comandos

### `health_check`

Verifica que el agente está activo.

**Request:**
```json
{ "action": "health_check" }
```

**Response:**
```json
{
  "status": "success",
  "action": "health_check",
  "version": "1.0.1",
  "platform": "windows",
  "documents_path": "C:\\Tramitedoc"
}
```

---

### `list_sign_apps`

Lista las aplicaciones de firma digital instaladas en el sistema.

**Request:**
```json
{ "action": "list_sign_apps" }
```

**Response:**
```json
{
  "status": "success",
  "action": "list_sign_apps",
  "sign_apps": [
    {
      "id": "autofirma",
      "name": "AutoFirma",
      "path": "C:\\Program Files\\AutoFirma\\AutoFirma.exe",
      "version": "1.8.2",
      "is_default": true
    }
  ]
}
```

---

### `list_certificates`

Lista los certificados de firma disponibles en el sistema (almacén nativo en Windows, DNIe/PKCS#11 en macOS/Linux).

**Request:**
```json
{
  "action": "list_certificates",
  "can": ""
}
```

| Campo | Tipo   | Requerido | Descripción |
|-------|--------|-----------|-------------|
| `can` | string | No        | CAN (Card Access Number) para tarjetas DNIe v3. Vacío si no aplica. |

**Response:**
```json
{
  "status": "success",
  "action": "list_certificates",
  "certificates": [
    {
      "id": "PNOPE-70207697",
      "subject": "CN=RAMIREZ GONZALES...",
      "issuer": "CN=ECEP-RENIEC CA Class 2 II",
      "serial_number": "491188...",
      "not_before": "2024-01-01T00:00:00+00:00",
      "not_after": "2027-01-01T00:00:00+00:00",
      "common_name": "RAMIREZ GONZALES MIGUEL FELICIANO FIR 70207697 hard",
      "is_valid": true,
      "source": "dnie",
      "dni": "70207697"
    }
  ],
  "count": 1
}
```

---

### `certificate_details`

Retorna los detalles técnicos de un certificado específico.

**Request:**
```json
{
  "action": "certificate_details",
  "certificate_id": "PNOPE-70207697"
}
```

| Campo            | Tipo   | Requerido | Descripción |
|------------------|--------|-----------|-------------|
| `certificate_id` | string | Sí        | ID del certificado obtenido de `list_certificates`. |

**Response:**
```json
{
  "status": "success",
  "action": "certificate_details",
  "message": "Certificate details",
  "data": "{\"subject\": \"...\", \"issuer\": \"...\", \"serial_number\": \"...\", \"not_before\": \"...\", \"not_after\": \"...\", \"signature_algo\": \"sha256\"}"
}
```

---

### `sign_document`

Descarga un PDF desde una URL, lo firma digitalmente y devuelve el archivo firmado en base64.

El archivo firmado se guarda en `TEMP/` con el sufijo `[F]` (ej. `contrato[F].pdf`).

Se requiere `certificate_id` (DNIe/Windows) **o** `pfx_url` (archivo PFX remoto).

**Request:**
```json
{
  "action": "sign_document",
  "url": "https://example.com/documento.pdf",
  "filename": "documento.pdf",
  "certificate_id": "PNOPE-70207697",
  "pin": "123456",
  "pfx_url": "",
  "pfx_password": "",
  "cargo": "Gerente Regional",
  "ruc": "20452393493",
  "motivo": "Aprobación",
  "lugar": "Ayacucho, Peru",
  "logo_path": "",
  "logo_url": "",
  "visto_bueno": false,
  "page_mode": "last",
  "pages": [],
  "stamp_x": 0.0,
  "stamp_y": 0.0
}
```

| Campo            | Tipo    | Requerido | Default            | Descripción |
|------------------|---------|-----------|--------------------|-------------|
| `url`            | string  | Sí        | —                  | URL del PDF a firmar. |
| `filename`       | string  | Sí        | —                  | Nombre del archivo (usado para guardar en TEMP). |
| `certificate_id` | string  | Sí*       | —                  | ID del certificado de `list_certificates`. |
| `pin`            | string  | No        | `""`               | PIN del token. Vacío si el dispositivo no lo requiere. |
| `pfx_url`        | string  | Sí*       | `""`               | URL del archivo `.pfx`. Alternativa a `certificate_id`. |
| `pfx_password`   | string  | No        | `""`               | Contraseña de exportación del `.pfx`. |
| `cargo`          | string  | No        | `""`               | Cargo del firmante (aparece en el stamp). |
| `ruc`            | string  | No        | `""`               | RUC de la entidad. |
| `motivo`         | string  | No        | `"Firma Digital"`  | Motivo de la firma. |
| `lugar`          | string  | No        | `"Ayacucho, Peru"` | Lugar de la firma. |
| `logo_path`      | string  | No        | `""`               | Ruta local al logo PNG. Usa el logo de assets si vacío. |
| `logo_url`       | string  | No        | `""`               | URL al logo PNG. Alternativa a `logo_path`. |
| `visto_bueno`    | bool    | No        | `false`            | Si `true`, aplica stamp de Visto Bueno (izquierda, apilable). |
| `page_mode`      | string  | No        | `"all"`            | Páginas a firmar: `"all"`, `"first"`, `"last"`, `"list"`. |
| `pages`          | int[]   | No        | `[]`               | Números de página (base 1) cuando `page_mode` es `"list"`. |
| `stamp_x`        | float   | No        | `0.0`              | Posición X del stamp (0.0–1.0, fracción del ancho). `0.0` usa el default. |
| `stamp_y`        | float   | No        | `0.0`              | Posición Y del stamp (0.0–1.0, fracción del alto). `0.0` usa el default. |
| `membrete_solo`  | bool    | No        | `false`            | Firma del **Numerador**: la apariencia es SOLO `nombre_doc` + `lugar_y_fecha` (sin logo ni bloque de firma). Sigue siendo firma PAdES real e incremental. Ubicable con `stamp_x`/`stamp_y`. |
| `nombre_doc`     | string  | Con `membrete_solo` | `""`      | Línea superior del sello (p.ej. el N° de documento completo `000123-2026-GRA/GG-OTIC`). |
| `lugar_y_fecha`  | string  | Con `membrete_solo` | `""`      | Línea inferior del sello (p.ej. `Ayacucho, 10 de Setiembre del 2026`). |

\* Se requiere `certificate_id` **o** `pfx_url`.

**Posicionamiento por defecto:**
- Firma normal: X=75%, Y=2% desde arriba → esquina superior derecha.
- Visto bueno: X=1%, Y=85% desde arriba → lado izquierdo. Se apila automáticamente sobre vistos buenos anteriores (+5pt de gap).
- `membrete_solo`: usa el default de firma normal si `stamp_x`/`stamp_y` son 0.

**Nombres de campos en el PDF:**
- Firma normal: `FirmaDigital1`, `FirmaDigital2`, ...
- Visto bueno: `VistoDigital1`, `VistoDigital2`, ... (compatible con SGD legacy)
- Numerador (`membrete_solo`): `NumeracionDigital1`, ...

**Response:**
```json
{
  "status": "success",
  "action": "sign_document",
  "path": "C:\\Tramitedoc\\TEMP\\documento[F].pdf",
  "filename": "documento[F].pdf",
  "message": "Documento firmado correctamente",
  "data": "<base64>",
  "size": 204800,
  "pages_stamped": 1
}
```

---

### `sign_membrete_document`

Firma la primera página con un stamp tipo membrete: banda transparente de ancho completo que incluye el bloque de firma (logo + nombre, cargo, fecha) en la esquina superior derecha, y los datos del documento (lugar/fecha y nombre del documento) alineados a la izquierda.

Se requiere `certificate_id` (DNIe/Windows) **o** `pfx_url` (archivo PFX remoto).

**Request:**
```json
{
  "action": "sign_membrete_document",
  "url": "https://example.com/carta.pdf",
  "filename": "carta.pdf",
  "certificate_id": "PNOPE-70207697",
  "pin": "123456",
  "pfx_url": "",
  "pfx_password": "",
  "cargo": "Gerente Regional",
  "ruc": "20452393493",
  "motivo": "Soy el autor del documento",
  "lugar": "Ayacucho, Peru",
  "logo_path": "",
  "logo_url": "",
  "lugar_y_fecha": "Ayacucho, 04 de junio del 2025",
  "nombre_doc": "CARTA N° 000078-2025-GRA/GG-ORADM"
}
```

| Campo            | Tipo   | Requerido | Default            | Descripción |
|------------------|--------|-----------|--------------------|-------------|
| `url`            | string | Sí        | —                  | URL del PDF. |
| `filename`       | string | Sí        | —                  | Nombre del archivo. |
| `certificate_id` | string | Sí*       | —                  | ID del certificado. |
| `pin`            | string | No        | `""`               | PIN del token. |
| `pfx_url`        | string | Sí*       | `""`               | URL del archivo `.pfx`. |
| `pfx_password`   | string | No        | `""`               | Contraseña del `.pfx`. |
| `cargo`          | string | No        | `""`               | Cargo del firmante. |
| `ruc`            | string | No        | `""`               | RUC de la entidad. |
| `motivo`         | string | No        | `"Firma Digital"`  | Motivo. |
| `lugar`          | string | No        | `"Ayacucho, Peru"` | Lugar de la firma. |
| `logo_path`      | string | No        | `""`               | Ruta local al logo PNG. |
| `logo_url`       | string | No        | `""`               | URL al logo PNG. |
| `lugar_y_fecha`  | string | **Sí**    | —                  | Texto de lugar y fecha del documento (ej. `"Ayacucho, 04 de junio del 2025"`). |
| `nombre_doc`     | string | **Sí**    | —                  | Título/número del documento (ej. `"CARTA N° 000078-2025-GRA/GG-ORADM"`). |

\* Se requiere `certificate_id` **o** `pfx_url`.

**Response:**
```json
{
  "status": "success",
  "action": "sign_membrete_document",
  "path": "C:\\Tramitedoc\\TEMP\\carta[F].pdf",
  "filename": "carta[F].pdf",
  "message": "Documento firmado con membrete correctamente",
  "data": "<base64>",
  "size": 210000,
  "pages_stamped": 1
}
```

---

### `download_and_open`

Descarga un archivo desde una URL, lo guarda en la subcarpeta indicada y lo abre con el visor del sistema operativo.

**Request:**
```json
{
  "action": "download_and_open",
  "url": "https://example.com/documento.pdf",
  "filename": "documento.pdf",
  "subfolder": "2025"
}
```

| Campo       | Tipo   | Requerido | Default      | Descripción |
|-------------|--------|-----------|--------------|-------------|
| `url`       | string | Sí        | —            | URL del archivo. |
| `filename`  | string | Sí        | —            | Nombre con el que se guarda. |
| `subfolder` | string | No        | año actual   | Subcarpeta dentro de `documents_path`. |

**Response:**
```json
{
  "status": "success",
  "action": "download_and_open",
  "path": "C:\\Tramitedoc\\2025\\documento.pdf",
  "filename": "documento.pdf"
}
```

---

### `open_base64_doc`

Recibe un archivo en base64, lo guarda en la subcarpeta indicada y lo abre con el visor del sistema.

**Request:**
```json
{
  "action": "open_base64_doc",
  "filename": "informe.pdf",
  "data": "<base64>",
  "subfolder": "2025"
}
```

| Campo       | Tipo   | Requerido | Default    | Descripción |
|-------------|--------|-----------|------------|-------------|
| `filename`  | string | Sí        | —          | Nombre del archivo a guardar. |
| `data`      | string | Sí        | —          | Contenido del archivo en base64. |
| `subfolder` | string | No        | año actual | Subcarpeta dentro de `documents_path`. |

**Response:**
```json
{
  "status": "success",
  "action": "open_base64_doc",
  "path": "C:\\Tramitedoc\\2025\\informe.pdf",
  "filename": "informe.pdf",
  "message": "Documento guardado y abierto correctamente"
}
```

---

### `read_file`

Lee un archivo guardado localmente y lo devuelve en base64.

**Request:**
```json
{
  "action": "read_file",
  "filename": "documento.pdf",
  "subfolder": "2025"
}
```

| Campo       | Tipo   | Requerido | Default    | Descripción |
|-------------|--------|-----------|------------|-------------|
| `filename`  | string | Sí        | —          | Nombre del archivo. |
| `subfolder` | string | No        | año actual | Subcarpeta dentro de `documents_path`. |

**Response:**
```json
{
  "status": "success",
  "action": "read_file",
  "filename": "documento.pdf",
  "data": "<base64>",
  "size": 102400
}
```

---

### `download_to_temp`

Descarga un archivo a la carpeta TEMP (no lo abre, solo lo descarga).

**Request:**
```json
{
  "action": "download_to_temp",
  "url": "https://example.com/documento.pdf",
  "filename": "documento.pdf"
}
```

**Response:**
```json
{
  "status": "success",
  "action": "download_to_temp",
  "path": "C:\\Tramitedoc\\TEMP\\documento.pdf",
  "filename": "documento.pdf"
}
```

---

### `open_folder`

Abre una carpeta en el explorador de archivos del sistema operativo.

**Request:**
```json
{
  "action": "open_folder",
  "subfolder": "2025"
}
```

| Campo       | Tipo   | Requerido | Default | Descripción |
|-------------|--------|-----------|---------|-------------|
| `subfolder` | string | No        | `""`    | Subcarpeta dentro de `documents_path`. Vacío abre la raíz. |

**Response:**
```json
{
  "status": "success",
  "action": "open_folder",
  "path": "C:\\Tramitedoc\\2025",
  "message": "Carpeta abierta correctamente"
}
```

---

### `convert_to_pdf`

Convierte un archivo DOCX (u Office) a PDF usando LibreOffice o Microsoft Word (COM). Si la conversión falla pero existe un PDF con el mismo nombre base, lo devuelve como fallback.

**Request:**
```json
{
  "action": "convert_to_pdf",
  "filename": "informe.docx",
  "subfolder": "2025"
}
```

| Campo       | Tipo   | Requerido | Default    | Descripción |
|-------------|--------|-----------|------------|-------------|
| `filename`  | string | Sí        | —          | Nombre del archivo DOCX. |
| `subfolder` | string | No        | año actual | Subcarpeta dentro de `documents_path`. |

**Response:**
```json
{
  "status": "success",
  "action": "convert_to_pdf",
  "filename": "informe.pdf",
  "data": "<base64>",
  "size": 85000
}
```

---

### `list_document_signatures`

Lista todas las firmas digitales presentes en un PDF (descargándolo por URL o leyéndolo desde disco).

**Request:**
```json
{
  "action": "list_document_signatures",
  "url": "https://example.com/firmado.pdf",
  "filename": "firmado.pdf",
  "subfolder": "TEMP"
}
```

| Campo       | Tipo   | Requerido | Default  | Descripción |
|-------------|--------|-----------|----------|-------------|
| `url`       | string | Sí*       | —        | URL del PDF. |
| `filename`  | string | Sí*       | `""`     | Nombre del archivo si ya está en disco. |
| `subfolder` | string | No        | `"TEMP"` | Subcarpeta donde buscar el archivo local. |

\* Se requiere `url` o `filename`.

**Response:**
```json
{
  "status": "success",
  "action": "list_document_signatures",
  "signatures": [
    {
      "field_name": "VistoDigital1",
      "name": "GIL GUILLEN Roni Efrain",
      "dni": "28269279",
      "subject": "Common Name: ...",
      "issuer": "Common Name: ECEP-RENIEC CA Class 3, ...",
      "serial": "25928880873522805214790",
      "location": "Ayacucho",
      "reason": "Doy V° B°",
      "date": "20260506155357-05'00'",
      "rect": [5, 50, 90, 125],
      "is_visto_bueno": true,
      "valid": true,
      "width_pt": 85,
      "height_pt": 75
    }
  ],
  "count": 1
}
```

**Campos de cada firma:**

| Campo            | Tipo    | Descripción |
|------------------|---------|-------------|
| `field_name`     | string  | Nombre del campo PDF: `FirmaDigital1`, `VistoDigital1`, etc. |
| `name`           | string  | Nombre limpio del firmante (sin sufijos FAU/FIR del cert). |
| `dni`            | string  | DNI extraído del certificado (8 dígitos). Vacío si no disponible. |
| `subject`        | string  | Subject completo del certificado X.509. |
| `issuer`         | string  | Emisor del certificado. |
| `serial`         | string  | Número de serie del certificado. |
| `location`       | string  | Lugar de la firma (campo `/Location` del PDF). |
| `reason`         | string  | Motivo de la firma (campo `/Reason` del PDF). |
| `date`           | string  | Fecha de firma en formato PDF (`YYYYMMDDHHmmss-HH'mm'`). |
| `rect`           | float[] | Bounding box del stamp: `[llx, lly, urx, ury]` en puntos PDF. |
| `is_visto_bueno` | bool    | `true` si es un Visto Bueno (detectado por nombre de campo o posición). |
| `valid`          | bool    | Validez estructural básica (byte range). |
| `width_pt`       | float   | Ancho del stamp en puntos. |
| `height_pt`      | float   | Alto del stamp en puntos. |

---

### `validate_document`

Valida criptográficamente todas las firmas de un PDF (incluye verificación de integridad y cobertura).

**Request:** Mismo formato que `list_document_signatures`.

```json
{
  "action": "validate_document",
  "url": "https://example.com/firmado.pdf",
  "filename": "firmado.pdf",
  "subfolder": "TEMP"
}
```

**Response:**
```json
{
  "status": "success",
  "action": "validate_document",
  "valid": true,
  "message": "Documento válido",
  "count": 2,
  "signatures": [
    {
      "field_name": "FirmaDigital1",
      "name": "GIL GUILLEN Roni Efrain",
      "dni": "28269279",
      "location": "Ayacucho",
      "reason": "Soy el autor del documento",
      "date": "20260506150047-05'00'",
      "is_visto_bueno": false,
      "valid": true,
      "structural_valid": true,
      "crypto_valid": true,
      "error": "",
      "width_pt": 155,
      "height_pt": 35
    }
  ]
}
```

**Campos adicionales respecto a `list_document_signatures`:**

| Campo              | Tipo   | Descripción |
|--------------------|--------|-------------|
| `structural_valid` | bool   | El byte range del PDF no ha sido alterado. |
| `crypto_valid`     | bool   | La firma criptográfica es válida y cubre el archivo/revisión completa. |
| `error`            | string | Descripción del error si la firma no es válida. |

---

## Estructura de carpetas

```
documents_path/
├── 2024/               ← archivos por año
├── 2025/
├── TEMP/               ← archivos temporales (firmados, descargas)
│   ├── documento.pdf
│   └── documento[F].pdf
└── ...
```

La carpeta TEMP se limpia automáticamente todos los días a la hora configurada (default: `02:00`).

---

## Configuración

Archivo de configuración JSON en:
- **Windows:** `C:\Tramitedoc\config.json`
- **macOS:** `~/Library/Application Support/tramitedoc/config.json`
- **Linux:** `~/.config/tramitedoc/config.json`

```json
{
  "websocket_port": 8765,
  "documents_path": "/Users/user/Documents/TDOCUMENTOS",
  "temp_cleanup_hour": "02:00",
  "auto_create_year_folders": true,
  "log_level": "info"
}
```

Assets de firma (logos) en:
- **Windows:** `C:\Tramitedoc\assets\`
- **macOS:** `~/Library/Application Support/tramitedoc/assets/`
- **Linux:** `~/.config/tramitedoc/assets/`

Archivos esperados en assets: `logo.png` (firma normal y membrete), `logo-vb.png` (visto bueno).

---

## Compatibilidad con SGD legacy

El agente es compatible con documentos firmados por el firmador legacy del SGD:
- Detecta campos `VistoDigital*` y `VistoBueno*` como vistos buenos.
- Apila nuevos vistos buenos encima de los existentes (legacy o propios).
- Extrae DNI tanto de certs `FIR`/`AUT` (DNI en el CN) como de certs `FAU` (DNI en `Serial Number: PNOPE-XXXXXXXX`).

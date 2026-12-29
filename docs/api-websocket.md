# Tramitedoc Agent — API WebSocket

Versión del agente: `2.x`. El protocolo es el mismo de las versiones 1.x: el SGD web
(`useAgentWebSocket`) funciona sin cambios. Contrato verificado en `contracts/ws/`.

El agente expone un servidor WebSocket en `ws://localhost:8765` (puerto configurable).

- Escucha **solo en loopback** (`127.0.0.1` y `::1`): no es accesible desde otros equipos.
- **Atiende a páginas web de cualquier dominio** (por defecto): un mismo instalador sirve a
  todas las entidades, sin configurar el dominio de cada SGD. Desde la 2.0.0 no hay lista de dominios:
  `allowed_origins` de una configuración o política anterior se ignora (el agente lo avisa en el
  registro). Solo se limita a las apps locales si la política del equipo no se puede leer. Siempre se aceptan
  las apps locales (`tauri://localhost`, `http://localhost:*`, `127.0.0.1`, `[::1]`) y los
  clientes sin `Origin` (programas locales).
- **Permiso por página:** con `confirm_sites` (activo por defecto), la primera vez que una página web
  usa el agente, un diálogo del sistema pregunta al usuario si la permite. Hasta que acepte, todo
  comando salvo `health_check` responde el error `site_not_allowed`, y `health_check` no trae
  `documents_path`. El comando espera la respuesta (hasta 60 s): conviene que el cliente tenga un
  tiempo de espera mayor la primera vez.
  - El permiso vale para esa dirección exacta (protocolo, dominio y puerto) y ese usuario del equipo.
    Se guarda en `sites.txt`, junto a `config.json`; al borrar la línea, el agente vuelve a preguntar.
  - Si el usuario rechaza o no contesta, no se vuelve a preguntar por esa página en 5 minutos.
  - Las páginas sin dirección propia (`Origin: null`) no pueden recibir permiso.
  - Las apps locales y los clientes sin `Origin` no lo necesitan. La firma se confirma aparte.
- **Límites para las páginas web:** el agente solo guarda y abre documentos (`pdf`, `doc`, `docx`,
  `xls`, `xlsx`, `ppt`, `pptx`, `odt`, `ods`, `odp`, `rtf`, `txt`, `csv`, `png`, `jpg`, `jpeg`), y
  `local_path` y `logo_path` deben estar en su carpeta de documentos (la ruta que devuelve
  `download_to_temp`). Las apps locales pueden usar cualquier ruta.
- **Confirmación (2.x):** con `confirm_signing` (activo por defecto), cuando una página web pide
  `sign_document`, `sign_membrete_document` o `sign_session`, el agente muestra un diálogo del
  sistema operativo con la página, el documento y el certificado; si el usuario no acepta en 60 s
  la firma se rechaza (`El usuario no autorizó la firma`). Las apps locales no lo piden.
  En Linux necesita `zenity` o `kdialog`.
- **Registro local (2.x):** cada intento de firma queda en `signatures.jsonl`, junto a
  `agent.log` (una línea JSON: hora, origen, acción, archivo, resultado, certificado, DNI,
  páginas y SHA-256 del PDF firmado).
- Mensajes de hasta 20 MB.

Para programas locales hay además una API **gRPC** (`proto/tramitedoc/v1`) en `127.0.0.1:8766`,
con un token de sesión que el agente genera al iniciar y guarda en su carpeta de configuración,
legible solo por el usuario.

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
  "version": "2.0.0",
  "platform": "windows",
  "documents_path": "C:\\Tramitedoc"
}
```

---

### `get_machine_info`

Datos del equipo (para trazabilidad en el SGD).

**Request:**

```json
{ "action": "get_machine_info" }
```

**Response:**

```json
{
  "status": "success",
  "action": "get_machine_info",
  "hostname": "PC-OTIC-01",
  "username": "jperez",
  "ip_address": "10.0.0.10",
  "mac_address": "00:11:22:33:44:55",
  "platform": "Windows",
  "platform_release": "10",
  "platform_version": "10.0.19045",
  "architecture": "AMD64",
  "agent_version": "2.0.0",
  "websocket_port": 8765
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

| Campo | Tipo   | Requerido | Descripción                                                         |
| ----- | ------ | --------- | ------------------------------------------------------------------- |
| `can` | string | No        | CAN (Card Access Number). Se acepta por compatibilidad; el agente no abre canal seguro (PACE), así que no se usa. |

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

| Campo            | Tipo   | Requerido | Descripción                                         |
| ---------------- | ------ | --------- | --------------------------------------------------- |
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

Descarga un PDF desde una URL (o toma uno local con `local_path`), lo firma digitalmente y devuelve el archivo firmado en base64.

**Cada página firmada es una firma PAdES distinta** (`FirmaDigital1..N`), en una revisión incremental propia.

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
  "lugar": "Lima, Peru",
  "logo_path": "",
  "logo_url": "",
  "visto_bueno": false,
  "page_mode": "last",
  "pages": [],
  "stamp_x": 0.0,
  "stamp_y": 0.0
}
```

| Campo            | Tipo   | Requerido           | Default            | Descripción                                                                                                                                                                                 |
| ---------------- | ------ | ------------------- | ------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `url`            | string | Sí\*\*              | —                  | URL del PDF a firmar.                                                                                                                                                                       |
| `local_path`     | string | Sí\*\*              | `""`               | Ruta de un PDF local: se firma y la salida queda **al lado** (no en `TEMP/`).                                                                                                               |
| `filename`       | string | Sí                  | —                  | Nombre del archivo (usado para guardar en TEMP).                                                                                                                                            |
| `certificate_id` | string | Sí\*                | —                  | ID del certificado de `list_certificates`.                                                                                                                                                  |
| `pin`            | string | No                  | `""`               | PIN del token. Vacío si el dispositivo no lo requiere.                                                                                                                                      |
| `pfx_url`        | string | Sí\*                | `""`               | URL del archivo `.pfx`. Alternativa a `certificate_id`.                                                                                                                                     |
| `pfx_password`   | string | No                  | `""`               | Contraseña de exportación del `.pfx`.                                                                                                                                                       |
| `cargo`          | string | No                  | `""`               | Cargo del firmante (aparece en el stamp).                                                                                                                                                   |
| `ruc`            | string | No                  | `""`               | RUC de la entidad.                                                                                                                                                                          |
| `motivo`         | string | No                  | `"Firma Digital"`  | Motivo de la firma.                                                                                                                                                                         |
| `lugar`          | string | No                  | `""`               | Lugar de la firma.                                                                                                                                                                          |
| `logo_path`      | string | No                  | `""`               | Ruta local al logo PNG. Usa el logo de assets si vacío.                                                                                                                                     |
| `logo_url`       | string | No                  | `""`               | URL al logo PNG. Alternativa a `logo_path`.                                                                                                                                                 |
| `logo_base64`    | string | No                  | `""`               | Logo PNG en base64 (acepta el prefijo `data:image/png;base64,`), máximo 512 KB decodificado. Si viene, tiene prioridad: `logo_url` y `logo_path` se ignoran. Base64 inválido o más de 512 KB → error `invalid_params`. |
| `visto_bueno`    | bool   | No                  | `false`            | Si `true`, aplica stamp de Visto Bueno (izquierda, apilable).                                                                                                                               |
| `page_mode`      | string | No                  | `"all"`            | Páginas a firmar: `"all"`, `"first"`, `"last"`, `"list"`.                                                                                                                                   |
| `pages`          | int[]  | No                  | `[]`               | Números de página (base 1) cuando `page_mode` es `"list"`.                                                                                                                                  |
| `stamp_x`        | float  | No                  | `0.0`              | Posición X del stamp (0.0–1.0, fracción del ancho). `0.0` usa el default.                                                                                                                   |
| `stamp_y`        | float  | No                  | `0.0`              | Posición Y del stamp (0.0–1.0, fracción del alto). `0.0` usa el default.                                                                                                                    |
| `membrete_solo`  | bool   | No                  | `false`            | Firma del **Numerador**: la apariencia es SOLO `nombre_doc` + `lugar_y_fecha` (sin logo ni bloque de firma). Sigue siendo firma PAdES real e incremental. Ubicable con `stamp_x`/`stamp_y`. |
| `nombre_doc`     | string | Con `membrete_solo` | `""`               | Línea superior del sello (p.ej. el N° de documento completo `000123-2026-ENT/GG-OTIC`).                                                                                                     |
| `lugar_y_fecha`  | string | Con `membrete_solo` | `""`               | Línea inferior del sello (p.ej. `Lima, 10 de Setiembre del 2026`).                                                                                                                      |

| `vb_orden` | int | No | `0` | Posición (base 1) del revisor en la lista de V°B°: su sello va a un slot fijo. `0` = se apila sobre el más alto. |
| `stamp_style` | string | No | `""` | Estilo del sello: `firma`, `visto_bueno` (igual a `visto_bueno: true`), `solo_logo` (solo el logo, 40 pt de alto; sin logo usa `firma`) o `recibido` (logo, `RECIBIDO`, fecha, firmante y cargo). `""` sigue a `visto_bueno`. Otro valor es error. No aplica al numerador ni al membrete. |
| `logo_label` | bool | No | `false` | Con el estilo `firma`, dibuja «\| Firma Digital» a la derecha del logo. El sello es más ancho: en la posición por defecto crece hacia la izquierda, y con `stamp_x` solo se mueve si se saldría de la hoja. No aplica a los demás estilos, al numerador ni al membrete. |
| `tsa_url` | string | No | config `tsa_url` | TSA RFC 3161. Con TSA la firma es PAdES-B-T y, si `ltv` está activo y la información de revocación está completa, PAdES-B-LT. |
| `client_name` | string | No | `"SGD Web"` | Cliente que pide la firma (va en la "Ubicación" PAdES para trazabilidad). |
| `client_version` | string | No | `""` | Versión del cliente. |

\* Se requiere `certificate_id` **o** `pfx_url`.
\*\* Se requiere `url` **o** `local_path`.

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
  "lugar": "Lima, Peru",
  "logo_path": "",
  "logo_url": "",
  "lugar_y_fecha": "Lima, 04 de junio del 2025",
  "nombre_doc": "CARTA N° 000078-2025-ENT/GG-ORADM"
}
```

| Campo            | Tipo   | Requerido | Default            | Descripción                                                                    |
| ---------------- | ------ | --------- | ------------------ | ------------------------------------------------------------------------------ |
| `url`            | string | Sí        | —                  | URL del PDF.                                                                   |
| `filename`       | string | Sí        | —                  | Nombre del archivo.                                                            |
| `certificate_id` | string | Sí\*      | —                  | ID del certificado.                                                            |
| `pin`            | string | No        | `""`               | PIN del token.                                                                 |
| `pfx_url`        | string | Sí\*      | `""`               | URL del archivo `.pfx`.                                                        |
| `pfx_password`   | string | No        | `""`               | Contraseña del `.pfx`.                                                         |
| `cargo`          | string | No        | `""`               | Cargo del firmante.                                                            |
| `ruc`            | string | No        | `""`               | RUC de la entidad.                                                             |
| `motivo`         | string | No        | `"Firma Digital"`  | Motivo.                                                                        |
| `lugar`          | string | No        | `""`               | Lugar de la firma.                                                             |
| `logo_path`      | string | No        | `""`               | Ruta local al logo PNG.                                                        |
| `logo_url`       | string | No        | `""`               | URL al logo PNG.                                                               |
| `logo_base64`    | string | No        | `""`               | Logo PNG en base64 (acepta el prefijo `data:image/png;base64,`), máximo 512 KB decodificado. Si viene, tiene prioridad: `logo_url` y `logo_path` se ignoran. Base64 inválido o más de 512 KB → error `invalid_params`. |
| `lugar_y_fecha`  | string | **Sí**    | —                  | Texto de lugar y fecha del documento (ej. `"Lima, 04 de junio del 2025"`). |
| `nombre_doc`     | string | **Sí**    | —                  | Título/número del documento (ej. `"CARTA N° 000078-2025-ENT/GG-ORADM"`).       |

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

### `sign_session`

**2.x.** Firma con el DNIe (o un certificado de la máquina) una sesión preparada por
`tramitedoc-api` para un usuario de Zitadel. El sistema web obtiene `session_id` y `ticket` de
`POST /api/sign-sessions` y se los pasa al agente; el agente descarga el documento con el ticket,
rechaza el certificado si su DNI no es el del usuario **antes de firmar**, firma y devuelve el PDF a
la API, que vuelve a verificarlo (original intacto, firmas válidas y de confianza, mismo DNI).

Solo acepta las APIs listadas en `trusted_apis` (vacío = ninguna).

**Request:**

```json
{
  "action": "sign_session",
  "api_url": "https://firma-api.example.gob.pe",
  "session_id": "6f1c…",
  "ticket": "tds_…",
  "certificate_id": "12345678-1a2b…",
  "pin": "123456"
}
```

**Response:**

```json
{
  "status": "success",
  "action": "sign_session",
  "session_id": "6f1c…",
  "session_status": "signed",
  "filename": "oficio[F].pdf",
  "pages_stamped": 1,
  "message": "Documento firmado y verificado por la API"
}
```

El PDF firmado lo descarga el sistema con su API key (`GET /api/sign-sessions/{id}/result`); el
navegador no lo recibe. Errores: API no confiable, ticket inválido o vencido, certificado de otro
DNI (no se llega a firmar) o rechazo de la API.

**Protocolo 2 (membrete y varias posiciones).** El agente pide el documento con
`X-Tramitedoc-Session-Protocol: 2`, así tramitedoc-api le entrega también:

- Sesiones con **membrete** (`options.kind: "membrete"`, `lugar_y_fecha`, `nombre_doc`): se firman
  como `sign_membrete_document` (una firma en la página 1).
- Sesiones con **varias posiciones** (`options.placements`): el agente firma cada posición sobre el
  resultado de la anterior y devuelve un solo PDF; `pages_stamped` es el total. El usuario aprueba
  una vez.

Los agentes anteriores no envían la cabecera: la API les responde 409 (actualizar el agente) en esas
sesiones y les sigue entregando las simples.

---

### `download_and_open`

Descarga un archivo desde una URL, lo guarda en la subcarpeta indicada y lo abre con el visor del sistema operativo.

**Request:**

```json
{
  "action": "download_and_open",
  "url": "https://example.com/documento.pdf",
  "filename": "documento.pdf",
  "year": "2025"
}
```

| Campo      | Tipo   | Requerido | Default    | Descripción                                                                         |
| ---------- | ------ | --------- | ---------- | ----------------------------------------------------------------------------------- |
| `url`      | string | Sí        | —          | URL del archivo.                                                                    |
| `filename` | string | Sí        | —          | Nombre con el que se guarda.                                                        |
| `year`     | string | No        | año actual | Carpeta del año dentro de `documents_path` (`subfolder` se ignora en este comando). |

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
  "year": "2025"
}
```

| Campo      | Tipo   | Requerido | Default    | Descripción                                                                         |
| ---------- | ------ | --------- | ---------- | ----------------------------------------------------------------------------------- |
| `filename` | string | Sí        | —          | Nombre del archivo a guardar.                                                       |
| `data`     | string | Sí        | —          | Contenido del archivo en base64.                                                    |
| `year`     | string | No        | año actual | Carpeta del año dentro de `documents_path` (`subfolder` se ignora en este comando). |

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

| Campo       | Tipo   | Requerido | Default    | Descripción                            |
| ----------- | ------ | --------- | ---------- | -------------------------------------- |
| `filename`  | string | Sí        | —          | Nombre del archivo.                    |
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

| Campo       | Tipo   | Requerido | Default | Descripción                                                |
| ----------- | ------ | --------- | ------- | ---------------------------------------------------------- |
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

| Campo       | Tipo   | Requerido | Default    | Descripción                            |
| ----------- | ------ | --------- | ---------- | -------------------------------------- |
| `filename`  | string | Sí        | —          | Nombre del archivo DOCX.               |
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

| Campo       | Tipo   | Requerido | Default  | Descripción                               |
| ----------- | ------ | --------- | -------- | ----------------------------------------- |
| `url`       | string | Sí\*      | —        | URL del PDF.                              |
| `filename`  | string | Sí\*      | `""`     | Nombre del archivo si ya está en disco.   |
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
      "location": "Lima",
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

| Campo            | Tipo    | Descripción                                                             |
| ---------------- | ------- | ----------------------------------------------------------------------- |
| `field_name`     | string  | Nombre del campo PDF: `FirmaDigital1`, `VistoDigital1`, etc.            |
| `name`           | string  | Nombre limpio del firmante (sin sufijos FAU/FIR del cert).              |
| `dni`            | string  | DNI extraído del certificado (8 dígitos). Vacío si no disponible.       |
| `subject`        | string  | Subject completo del certificado X.509.                                 |
| `issuer`         | string  | Emisor del certificado.                                                 |
| `serial`         | string  | Número de serie del certificado.                                        |
| `location`       | string  | Lugar de la firma (campo `/Location` del PDF).                          |
| `reason`         | string  | Motivo de la firma (campo `/Reason` del PDF).                           |
| `date`           | string  | Fecha de firma en formato PDF (`YYYYMMDDHHmmss-HH'mm'`).                |
| `rect`           | float[] | Bounding box del stamp: `[llx, lly, urx, ury]` en puntos PDF.           |
| `is_visto_bueno` | bool    | `true` si es un Visto Bueno (detectado por nombre de campo o posición). |
| `valid`          | bool    | Validez estructural básica (byte range).                                |
| `width_pt`       | float   | Ancho del stamp en puntos.                                              |
| `height_pt`      | float   | Alto del stamp en puntos.                                               |

---

### `validate_document`

Valida todas las firmas de un PDF: integridad (el contenido firmado no cambió), firma criptográfica, cobertura, cadena de confianza, revocación y sello de tiempo.

Raíces de confianza: las CAs de la TSL de INDECOPI más las de `trust_anchors`. La revocación se toma primero de la información incrustada en el PDF (`/DSS`) y, con `validation_online`, de OCSP/CRL en línea (completando la cadena por AIA).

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
      "location": "Lima",
      "reason": "Soy el autor del documento",
      "date": "20260506150047-05'00'",
      "is_visto_bueno": false,
      "valid": true,
      "structural_valid": true,
      "crypto_valid": true,
      "trust_chain_verified": true,
      "error": "",
      "width_pt": 155,
      "height_pt": 35
    }
  ]
}
```

**Campos adicionales respecto a `list_document_signatures`:**

| Campo                  | Tipo   | Descripción                                                                                                                                                          |
| ---------------------- | ------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `structural_valid`     | bool   | El `ByteRange` de la firma es coherente con el archivo.                                                                                                              |
| `crypto_valid`         | bool   | El contenido firmado **no fue modificado**, la firma criptográfica es válida, cubre el archivo o la revisión completa y el certificado no estaba revocado al firmar. |
| `trust_chain_verified` | bool   | Hay cadena hasta una raíz de confianza. **No** forma parte de `valid`.                                                                                               |
| `error`                | string | Problemas encontrados si la firma no es válida (p. ej. "el documento fue modificado después de firmarse").                                                           |

`valid` de cada firma = `structural_valid` y `crypto_valid`. El `valid` general es falso si alguna firma no es válida; un PDF sin firmas responde `valid: true` con `count: 0`.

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

Archivo `config.json` (por usuario; si no existe se crea con los valores por defecto):

- **Windows:** `%LOCALAPPDATA%\Tramitedoc\config.json`
- **macOS:** `~/Library/Application Support/tramitedoc/config.json`
- **Linux:** `~/.config/tramitedoc/config.json`

```json
{
  "websocket_port": 8765,
  "documents_path": "C:\\Users\\jperez\\Documents\\TDOCUMENTOS",
  "temp_cleanup_hour": "02:00",
  "auto_create_year_folders": true,
  "log_level": "info",
  "tsl_url": "http://iofe.indecopi.gob.pe/TSL/tsl-pe.xml",
  "logo_url": "",
  "tsa_url": "",
  "grpc_port": 8766,
  "contact_email": "",
  "trust_anchors": [],
  "ltv": true,
  "validation_online": true,
  "trusted_apis": [],
  "confirm_signing": true,
  "confirm_sites": true,
  "update_url": "https://sign.stella.org.pe",
  "update_channel": "latest",
  "auto_update": true
}
```

| Campo               | Descripción                                                                                                           |
| ------------------- | --------------------------------------------------------------------------------------------------------------------- |
| `grpc_port`         | gRPC local en `127.0.0.1`. `0` lo desactiva.                                                                          |
| `tsa_url`           | TSA RFC 3161 por defecto (vacío = PAdES-B-B).                                                                         |
| `trust_anchors`     | Certificados raíz adicionales a la TSL (rutas PEM o DER).                                                             |
| `ltv`               | Con TSA, incrustar cadenas y revocación (PAdES-B-LT).                                                                 |
| `validation_online` | Al validar, consultar AIA, OCSP y CRL en línea. En `false` solo se usa lo que trae el PDF.                            |
| `confirm_signing`   | Pedir confirmación en un diálogo del sistema antes de que una página web firme. Por defecto `true`.                  |
| `confirm_sites`     | Pedir permiso al usuario, una vez por página, antes de que una página web use el agente. Por defecto `true`.          |
| `trusted_apis`      | URLs base de `tramitedoc-api` cuyas sesiones de firma (`sign_session`) acepta el agente. Vacío = ninguna.              |
| `update_url`        | Servidor de versiones (dominio del bucket de R2): `<update_url>/<canal>.json` y `v<versión>/`.                        |
| `update_channel`    | `latest` (todos) o `beta` (grupo piloto).                                                                             |
| `auto_update`       | La tarea de actualización instala las versiones nuevas. En equipos administrados lo decide `policy.json`.             |

### Variables de entorno

Cada campo se puede sobrescribir con `APP__SECCION__CLAVE` (prioridad:
`config.json` < entorno < `policy.json`). Listas separadas por comas; booleanos `true/false`,
`1/0`, `yes/no`, `on/off`. Un valor inválido se ignora con un aviso en el log. Plantilla completa:
[`.env.example`](../.env.example).

| Sección      | Variable                                          | Campo                      |
| ------------ | ------------------------------------------------- | -------------------------- |
| `SERVER`     | `APP__SERVER__WS_PORT`               | `websocket_port`           |
|              | `APP__SERVER__GRPC_PORT`             | `grpc_port`                |
|              | `APP__SECURITY__TRUSTED_APIS`        | `trusted_apis`             |
|              | `APP__SECURITY__CONFIRM_SIGNING`     | `confirm_signing`          |
|              | `APP__SECURITY__CONFIRM_SITES`       | `confirm_sites`            |
| `DOCUMENTS`  | `APP__DOCUMENTS__PATH`               | `documents_path`           |
|              | `APP__DOCUMENTS__AUTO_CREATE_YEAR_FOLDERS` | `auto_create_year_folders` |
|              | `APP__DOCUMENTS__TEMP_CLEANUP_HOUR`  | `temp_cleanup_hour`        |
| `LOG`        | `APP__LOG__LEVEL`                    | `log_level`                |
| `SIGNING`    | `APP__SIGNING__TSA_URL`              | `tsa_url`                  |
|              | `APP__SIGNING__LTV`                  | `ltv`                      |
|              | `APP__SIGNING__LOGO_URL`             | `logo_url`                 |
|              | `APP__SIGNING__CONTACT_EMAIL`        | `contact_email`            |
| `VALIDATION` | `APP__VALIDATION__TSL_URL`           | `tsl_url`                  |
|              | `APP__VALIDATION__TRUST_ANCHORS`     | `trust_anchors`            |
|              | `APP__VALIDATION__ONLINE`            | `validation_online`        |
| `UPDATE`     | `APP__UPDATE__URL`                   | `update_url`               |
|              | `APP__UPDATE__CHANNEL`               | `update_channel`           |
|              | `APP__UPDATE__AUTO`                  | `auto_update`              |

### Política del equipo

El administrador puede fijar `trusted_apis`, `confirm_signing`, `confirm_sites`, `contact_email`, `update_url`,
`update_channel`, `auto_update` y `allow_unsigned_updates` para todos los
usuarios del equipo en un `policy.json` que **reemplaza** esos campos del `config.json` de cada
usuario (los que no trae se dejan como estén). Si existe pero no se puede leer, el agente solo
atiende apps locales. `allowed_origins` ya no se usa: si una política anterior lo trae, se ignora.

- **Windows:** `C:\Tramitedoc\policy.json` (solo Administradores y SYSTEM pueden escribirlo)
- **macOS:** `/Library/Application Support/tramitedoc/policy.json`
- **Linux:** `/etc/tramitedoc/policy.json`

```json
{"trusted_apis": ["https://firma-api.example.gob.pe"], "confirm_signing": true}
```

Los instaladores lo escriben con estos parámetros (sin ellos se conserva la política existente; si
se pasa alguno, la política se reescribe solo con los que se pasan):

```bat
tramitedoc-agent-setup-windows.exe /VERYSILENT /CONTACT="oti@example.gob.pe" /APIS="https://firma-api.example.gob.pe" /CONFIRM=1 /CHANNEL=latest /AUTOUPDATE=1
```

```bash
make install/macos APIS="https://firma-api.example.gob.pe" CONFIRM=1 CHANNEL=beta
```

| Parámetro (Inno `/X=`, scripts `X=`) | Campo                    |
| ------------------------------------ | ------------------------ |
| `APIS`                               | `trusted_apis`           |
| `CONFIRM` (`0`/`1`)                  | `confirm_signing`        |
| `CONTACT`                            | `contact_email`          |
| `UPDATE_URL`                         | `update_url`             |
| `CHANNEL` (`latest`/`beta`)          | `update_channel`         |
| `AUTOUPDATE` (`0`/`1`)               | `auto_update`            |
| `ALLOW_UNSIGNED` (`0`/`1`)           | `allow_unsigned_updates` |

`allow_unsigned_updates` solo se lee de `policy.json` (nunca del `config.json`): permite actualizar
un agente sin firmar (betas). Ver [actualización automática](release.md#actualización-automática).

Logs: `%LOCALAPPDATA%\Tramitedoc\logs\agent.log` (Windows), `~/Library/Logs/tramitedoc/agent.log`
(macOS), `~/.config/tramitedoc/logs/agent.log` (Linux).

Assets de firma (logos):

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

# tramitedoc-agent (Python)

Agente WebSocket local para firma digital de documentos PDF. Reescritura en Python del agente Go original.

Este repositorio contiene **solo el agente** (y su modo API REST). Cualquier
sistema se integra con él por WebSocket (`ws://localhost:8765`): el SGD web, la
app de escritorio **Firma GRA** (repo aparte [`tramitedoc-gui`](../tramitedoc-gui))
u otros clientes. El agente no depende de la GUI.

Los binarios que publica `.github/workflows/release.yml` en R2
(`v<versión>/tramitedoc-agent.exe`, `latest.json`) son los que el instalador de
Windows de la GUI descarga para incluir el agente: no cambies esos nombres sin
actualizar `scripts/fetch-agent.ps1` del repo de la GUI.

## Requisitos

- Python 3.11+
- [uv](https://docs.astral.sh/uv/) >= 0.4
- **macOS/Linux**: Lector de tarjetas PC/SC con soporte para DNIe peruano
  - macOS: `brew install pcsc-lite` (generalmente incluido con los drivers del lector)
  - Linux: `sudo apt install pcscd libpcsclite-dev`
- **Windows**: Controladores del lector de tarjeta (DNIe V1/V2 via CNG/CAPI; DNIe V3 requiere controladores RENIEC)

## Instalación

```bash
# Clonar o descargar el proyecto
cd tramitedoc-agent-py

# Instalar dependencias (crea el virtualenv automáticamente)
uv sync
```

Para incluir dependencias de desarrollo (PyInstaller):

```bash
uv sync --group dev
```

## Uso

### Iniciar el agente

```bash
uv run tramitedoc-agent
```

El agente escucha en `ws://localhost:8765` por defecto.

### Configuración

Al primer inicio se crea el archivo de configuración en:

- **Windows**: `%APPDATA%\TramitedocAgent\config.json`
- **macOS**: `~/Library/Application Support/TramitedocAgent/config.json`
- **Linux**: `~/.config/TramitedocAgent/config.json`

Opciones disponibles:

```json
{
  "websocket_port": 8765,
  "documents_path": "/ruta/a/Documentos/TramitedocAgent",
  "log_level": "INFO",
  "temp_cleanup_hour": "02:00"
}
```

### Assets (fuentes y logo)

Copiar los assets del proyecto original al directorio de assets del sistema:

- **Windows**: `%APPDATA%\TramitedocAgent\assets\`
- **macOS**: `~/Library/Application Support/TramitedocAgent/assets\`
- **Linux**: `~/.config/TramitedocAgent/assets/`

Assets necesarios:
- `OpenSans-Regular.ttf` — fuente para el sello visual
- `logo.png` — logo para el sello (opcional)

## Compilar binario standalone

Requiere el grupo `dev`:

```bash
uv sync --group dev
uv run pyinstaller --onefile --name tramitedoc-agent \
    src/tramitedoc_agent/main.py
```

El binario queda en `dist/tramitedoc-agent`.

## Protocolo WebSocket

### Request

```json
{ "action": "nombre_comando", "campo1": "valor1", ... }
```

Los campos del payload van aplanados junto a `action` (igual que el agente Go original).

### Response (éxito)

```json
{ "status": "success", "action": "nombre_comando", "campo": "valor" }
```

### Response (error)

```json
{ "status": "error", "error": "tipo_error", "message": "descripción" }
```

## Comandos

### `health_check`

Verifica que el agente esté activo.

```json
{ "action": "health_check" }
```

Respuesta: `version`, `platform`, `documents_path`.

---

### `list_sign_apps`

Lista las aplicaciones de firma detectadas en el sistema.

```json
{ "action": "list_sign_apps" }
```

Respuesta: `sign_apps` (lista de `id`, `name`, `path`, `version`, `is_default`).

---

### `list_certificates`

Lista los certificados digitales disponibles (DNIe o tienda de Windows).

```json
{ "action": "list_certificates", "can": "" }
```

| Campo | Tipo   | Descripción                          |
|-------|--------|--------------------------------------|
| `can` | string | CAN para DNIe V3 (puede ir vacío)    |

Respuesta: `certificates` (lista), `count`.

---

### `certificate_details`

Detalle de un certificado por ID.

```json
{ "action": "certificate_details", "certificate_id": "12345678-abc" }
```

---

### `download_and_open`

Descarga un PDF desde una URL y lo abre con el visor predeterminado.

```json
{
  "action": "download_and_open",
  "url": "https://...",
  "filename": "documento.pdf",
  "subfolder": "2024"
}
```

---

### `open_base64_doc`

Guarda un documento codificado en base64 y lo abre.

```json
{
  "action": "open_base64_doc",
  "data": "<base64>",
  "filename": "documento.pdf",
  "subfolder": "2024"
}
```

---

### `read_file`

Lee un archivo y devuelve su contenido en base64.

```json
{
  "action": "read_file",
  "filename": "documento.pdf",
  "subfolder": "2024"
}
```

Respuesta: `data` (base64), `size`.

---

### `open_folder`

Abre una carpeta del árbol de documentos en el explorador de archivos.

```json
{ "action": "open_folder", "subfolder": "2024" }
```

---

### `download_to_temp`

Descarga un archivo a la carpeta TEMP (sin abrirlo).

```json
{
  "action": "download_to_temp",
  "url": "https://...",
  "filename": "documento.pdf"
}
```

Respuesta: `path`, `filename`, `size`.

---

### `sign_document`

Descarga y firma digitalmente un PDF.

```json
{
  "action": "sign_document",
  "url": "https://...",
  "filename": "documento.pdf",
  "subfolder": "2024",
  "certificate_id": "12345678-abc",
  "pin": "123456",
  "cargo": "Gerente General",
  "ruc": "20123456789",
  "motivo": "Aprobación",
  "lugar": "Lima",
  "logo_url": "https://...",
  "stamp_x": 0.75,
  "stamp_y": 0.02,
  "visto_bueno": false,
  "page_mode": "all",
  "pages": ""
}
```

| Campo          | Tipo    | Descripción                                              |
|----------------|---------|----------------------------------------------------------|
| `page_mode`    | string  | `all`, `first`, `last`, `odd`, `even`, `list`           |
| `pages`        | string  | Páginas específicas si `page_mode=list`, ej: `[1,3]`  |
| `visto_bueno`  | bool    | Si `true`, sello vertical con logo arriba               |
| `stamp_x/y`    | float   | Posición del sello (0..1, relativo al ancho/alto)        |

Respuesta: `data` (base64 del PDF firmado), `path`, `filename`, `size`, `pages_stamped`.

## Logs

Los logs se escriben en formato JSON (compatible con el agente Go):

```json
{"level":"info","msg":"Servidor WebSocket escuchando en ws://localhost:8765","time":"2024-01-15 10:30:00"}
```

Ubicación del archivo de log:

- **Windows**: `%APPDATA%\TramitedocAgent\agent.log`
- **macOS**: `~/Library/Application Support/TramitedocAgent/agent.log`
- **Linux**: `~/.config/TramitedocAgent/agent.log`

## Estructura del proyecto

```
tramitedoc-agent/
├── pyproject.toml
├── README.md
└── src/
    └── tramitedoc_agent/
        ├── main.py              # Entry point
        ├── server.py            # WebSocket server + dispatcher
        ├── config.py            # Config dataclass + constants
        ├── models.py            # Certificate, SignApp, SignRequest
        ├── logger.py            # JSON formatter
        ├── filesystem/
        │   ├── folders.py       # Folder initialization + TEMP cleanup
        │   └── operations.py    # Download, read/write base64, path validation
        ├── launcher/
        │   ├── detector.py      # Sign app detection
        │   └── platform.py      # open_file / open_folder / open_with_app
        ├── handlers/
        │   ├── files.py         # download_and_open, open_base64_doc, read_file, download_to_temp
        │   ├── folder.py        # open_folder
        │   └── signing.py       # sign_document
        └── signature/
            ├── derutil.py       # BER/ASN.1 utilities
            ├── pdf_signer.py    # pyHanko PDF signing orchestrator
            ├── certificates/
            │   ├── windows.py   # CNG/CAPI certificate store (Windows)
            │   └── unix.py      # DNIe certificate reading (macOS/Linux)
            ├── dnie/
            │   ├── connect.py   # PC/SC card connection
            │   ├── version.py   # ATR-based version detection
            │   ├── reader.py    # APDU cert reading (V1/V2)
            │   └── signer.py    # APDU signing (V1/V2)
            └── stamper/
                ├── models.py    # StampData, StampBounds
                ├── pages.py     # Page mode resolution
                ├── renderer.py  # PIL stamp image rendering
                └── injector.py  # PDF stamp coordinate calculation
```

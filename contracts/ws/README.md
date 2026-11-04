# Contrato WebSocket congelado

Respuestas **reales** del agente Python (v1.1.8), capturadas en `cases/*.json`. La versión Rust
debe producir las mismas respuestas para los mismos requests: el SGD web (`useAgentWebSocket`)
depende de este formato.

## Cómo se generan

```bash
uv sync --python 3.12
uv run python scripts/fase0/make_pki.py          # solo la primera vez
uv run python scripts/fase0/make_source_pdfs.py
uv run python scripts/fase0/capture_ws.py --tsa-url http://timestamp.digicert.com
```

`capture_ws.py` ejecuta el dispatcher real (`server._dispatch`) en proceso. Solo reemplaza lo que
depende del equipo: abrir archivos o carpetas, apps de firma instaladas, almacén de certificados
y DNIe, y conversión con LibreOffice o Word. La firma usa pyHanko de verdad, con un PFX de prueba
que se sirve por HTTP local. La captura actual se hizo en macOS.

## Formato de cada caso

```json
{
  "name": "sign_document-3p-all",
  "description": "3 páginas, todas (una firma por página)",
  "request":  { "action": "sign_document", "...": "..." },
  "response": { "status": "success", "action": "sign_document", "...": "..." },
  "side_effects": { "opened": ["<DOCS>/2020/abrir.pdf"] }
}
```

Marcadores de normalización (el adaptador Rust debe aplicar los mismos antes de comparar):

- `<DOCS>`: `documents_path`, siempre con `/` como separador.
- `<YEAR>`: año actual (cuando el request no trae `year`).
- `<HTTP>`: servidor HTTP local de la captura.
- `<base64:N>`: campo `data` en base64 que decodifica a N bytes.
- `<PDF_DATE>`: fecha PDF de firma (`/M`).
- `<VERSION>`, `<PLATFORM>`, `<HOSTNAME>`, ...: datos del equipo.

`tests/contracts.rs` del crate `td-ws` carga estos casos en `cargo test`.

## Reglas del protocolo (verificadas por los tests)

1. **Éxito:** `{"status": "success", "action": <acción>, ...campos}`.
2. **Error:** exactamente `{"status": "error", "error": <tipo>, "message": <texto>}`, sin `action`.
3. **Los campos vacíos se omiten** en las respuestas exitosas (`null`, `""`, `[]`, `{}`), pero
   `false` y `0` se conservan. Ej.: un PDF sin firmas responde `count: 0` y **sin** `signatures`.
4. Tipos de error en uso: `invalid_json`, `unknown_command`, `invalid_params` (solo
   `certificate_details`) y `handler_error` para **cualquier** excepción, incluidos parámetros
   faltantes y `CAN_REQUIRED`. El SGD distingue casos por el texto de `message`.

## Diferencias entre la documentación y el código

`docs/api-websocket.md` no coincide con lo que hace el código. **El contrato es lo que hace el
código**:

- `get_machine_info` existe y no está documentado (hay 15 comandos, no 14).
- `download_and_open` y `open_base64_doc` leen **`year`**, no `subfolder`: `subfolder` se ignora
  (caso `download_and_open-subfolder-ignored`). En cambio, `read_file` y `convert_to_pdf` aceptan
  ambos.
- `sign_document` acepta campos no documentados: `local_path` (firma un archivo local y deja la
  salida al lado), `vb_orden`, `tsa_url`, `client_name` y `client_version`.
- `validate_document` devuelve `trust_chain_verified`, que no está documentado.
- `page_mode` por defecto es `"all"`, y **cada página firmada es una firma distinta**
  (`FirmaDigital1..N`), no un sello por página dentro de una misma firma.

## Hallazgos que la versión Rust no debe copiar

Se documentan aquí para decidir si se corrigen también en Python. Los fixtures reflejan el
comportamiento **actual**:

- **`validate_document` da por válido un PDF alterado** (caso `validate_document-tampered`):
  `crypto_valid` solo revisa `revoked` y `coverage`, e ignora `status.intact` y `status.valid` de
  pyHanko. pyHanko sí detecta la alteración (`intact=False`).
- **`trust_chain_verified` es `true` aunque la cadena no se pudo construir**: pyHanko captura el
  `PathBuildingError` internamente y el handler pone `True` sin mirar `status.trusted`. Los
  fixtures usan una CA de prueba que no es de confianza y aun así marcan `true`.
- **Con TSA configurada, firmar con una cadena que no se puede validar falla por completo**
  (caso `sign_document-tsa`, "The signer's certificate could not be validated"). No cae a
  PAdES-B-B.
- `broken-xref.pdf` se rechaza al contar páginas (`handler_error`), aunque `strict=False`.
- Rutas sin sanear: `filename`, `subfolder` y `year` se concatenan a `documents_path` sin validar
  `..`.

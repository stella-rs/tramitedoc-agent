# Contrato WebSocket congelado

Respuestas **reales** de la versión 1.1.8 del agente, capturadas en `cases/*.json`. El agente
debe producir las mismas respuestas para los mismos requests: el SGD web (`useAgentWebSocket`)
depende de este formato.

## Origen

Se capturaron una sola vez ejecutando el dispatcher real de la 1.x
(`tramitedoc-agent-py`) en proceso. Solo se reemplazó lo que depende del equipo:
abrir archivos o carpetas, apps de firma instaladas y conversión con LibreOffice
o Word. Para certificados se simuló **solo el hardware**: la tarjeta DNIe (que
devuelve `fir.pem` con bytes de relleno, como una lectura APDU real) y las
identidades del Keychain (`fau`, `apple-dev`, `root-ca`, `noku`, `expired`). El
modelo, los filtros y los ids los armó el código real de la 1.x, y la firma pasó
por su motor real con un PFX de prueba servido por HTTP local. La captura se hizo
en macOS.

Los fixtures están congelados: **no se regeneran**. Si alguna vez hiciera falta,
el script de captura quedó en el historial
(`git show 85e529a:scripts/fase0/capture_ws.py`) y necesita el código de la 1.x.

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
   `certificate_details` sin `certificate_id`) y `handler_error` para **cualquier** excepción,
   incluidos los parámetros faltantes. El SGD distingue casos por el texto de `message`.

## Certificados: detalles de formato

- `list_certificates`: fechas con `str(datetime)` (`2026-01-01 00:00:00+00:00`) y número de serie
  en **hexadecimal** (`1001`).
- `certificate_details`: `data` es un JSON **en texto** (`json.dumps`, con `ensure_ascii=True`),
  con fechas `isoformat()` (`2026-01-01T00:00:00+00:00`) y número de serie en **decimal** (`4097`).
- `subject`/`issuer`: RFC 4514 de `cryptography`, en orden inverso, con OID numérico para lo que
  no tiene nombre corto (`2.5.4.42=` GN, `2.5.4.4=` SN, `2.5.4.5=` serialNumber).
- Ids: DNIe y Windows `<dni>-<serial hex>` (o solo el serial si no hay DNI); Keychain
  `keychain-<sha1 del DER>`.
- DNI: el DNIe lo toma solo del CN (`FIR`/`AUT`); Windows y Keychain prueban primero
  `serialNumber` (`PNOPE-`, `PNOJ-`, `DNI:`).
- `can` no es el CAN del DNIe v3: filtra por DNI los certificados de Keychain y Windows (los que no
  tienen DNI pasan siempre). El DNIe no se filtra. En el código actual no hay ningún
  `CAN_REQUIRED`.
- Keychain: se descartan firma de código (EKU `codeSigning`), emisores con "Apple" en `O=` y CAs.
  Los vencidos **se listan** con `is_valid: false`.
- En macOS y Linux, un id que no es de Keychain se resuelve leyendo el DNIe **sin comparar el id**
  (caso `certificate_details-unknown`).
- Los errores que vienen de `KeyError` llevan comillas simples:
  `'Identidad de Keychain no encontrada: …'`.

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

## Firma (fase 3): qué se compara

Los PDFs firmados por la 2.x no son idénticos byte a byte a los de la 1.x, así que en las
respuestas de firma no se comparan `data` ni `size` (solo que sean coherentes). Sí se compara
todo lo demás, y `list_document_signatures` sobre los PDFs firmados por Rust debe coincidir con lo
que la 1.x listó de los suyos: firmante, motivo, "Ubicación", V°B°, `/Rect` y tamaños. Diferencias
declaradas en `services/tramitedoc-agent/tests/contract_phase3.rs`:

- "Ubicación": la 2.x escribe `Firma <versión>`; los fixtures conservan el `Firma GRA <versión>` que capturó la 1.x.
- `sign_document-tsa`: la 2.x firma PAdES-B-T; la 1.x fallaba (intentaba LTV sin poder validar la cadena).
- `sign_document-broken-xref`: mensaje propio ("No se pudo leer el PDF: tabla xref dañada …").
- `sign_document-bad-pfx-password`: se compara el prefijo; el detalle viene de la biblioteca PKCS#12.
- `validate_document-tampered`: la 2.x detecta la alteración (`valid: false`, `crypto_valid: false`).
  Los demás `validate_document` coinciden con la 1.x validando con la CA de prueba como raíz.

## Comandos nuevos de la 2.x

- `sign_session`: firma una sesión de `tramitedoc-api` (DNIe de un usuario de Zitadel). No existe
  en la 1.x, así que no tiene casos congelados; la prueba es
  `services/tramitedoc-agent/tests/sign_session.rs`. Ver `docs/api-websocket.md#sign_session`.

## Hallazgos de la 1.x que no se copian

Se documentan aquí para decidir si se corrigen también en la 1.x (`tramitedoc-agent-py`). Los
fixtures reflejan su comportamiento:

- **`validate_document` da por válido un PDF alterado** (caso `validate_document-tampered`;
  corregido en la 2.x):
  `crypto_valid` solo revisa `revoked` y `coverage`, e ignora `status.intact` y `status.valid` de
  pyHanko. pyHanko sí detecta la alteración (`intact=False`).
- **`trust_chain_verified` es `true` aunque la cadena no se pudo construir** (corregido en la 2.x,
  con las CAs de la TSL como raíces): pyHanko captura el
  `PathBuildingError` internamente y el handler pone `True` sin mirar `status.trusted`. Los
  fixtures usan una CA de prueba que no es de confianza y aun así marcan `true`.
- **Con TSA configurada, firmar con una cadena que no se puede validar falla por completo**
  (caso `sign_document-tsa`, "The signer's certificate could not be validated"). No cae a
  PAdES-B-B.
- `broken-xref.pdf` se rechaza al contar páginas (`handler_error`), aunque `strict=False`.
- **DNIe con certificado ilegible**: la 1.x construye un certificado "sintético" firmado con una
  clave EC aleatoria y lo usa en la firma, así que la firma resultante no se puede validar. La
  versión Rust devuelve un error.
- **CAPI legacy en Windows**: `CryptSignHash` devuelve la firma en little-endian y la 1.x no la
  invierte, así que esas firmas no deberían verificar. Si `CALG_SHA_256` no está disponible, la 1.x
  cae a SHA-1/MD5 con un digest SHA-256, lo que tampoco funciona. Rust invierte la firma y, si el
  proveedor no soporta el hash, devuelve un error claro.
- `verify_pin` interpreta cualquier SW `>= 0x63C0` como "PIN incorrecto" (incluido, por ejemplo,
  `6A82`). Rust solo usa ese mensaje para `63Cx`.
- Rutas sin sanear: `filename`, `subfolder` y `year` se concatenan a `documents_path` sin validar
  `..`.

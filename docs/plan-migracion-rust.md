# Plan de migración de tramitedoc-agent a Rust

> **Registro histórico.** Las seis fases están implementadas; la arquitectura vigente está en el
> `README.md`. La versión 1.x (Python) vive en el repositorio `tramitedoc-agent-py`. Los scripts
> de la fase 0 y la fase 5 que se mencionan abajo ya no están en este repositorio: quedan en el
> historial de git (`git show 85e529a:scripts/...`).

Reescritura del agente (hoy Python, ~6.900 líneas) en Rust, con **arquitectura hexagonal** y
**gRPC** como nueva interfaz de comunicación. Windows 7 queda fuera de alcance.

La versión Python se mantiene en producción hasta que la versión Rust alcance paridad funcional y
pase la validación de firmas. No hay "big bang": cada fase termina con algo verificable.

---

## 1. Objetivos

- Un solo binario nativo por plataforma (Windows, macOS, Linux), sin runtime de Python ni PyInstaller.
- Paridad funcional con los 14 comandos WebSocket actuales y la API REST.
- Firmas PAdES equivalentes o mejores que las de pyHanko (B-B, B-T, B-LT).
- Dominio aislado de transporte e infraestructura (hexagonal), testeable sin hardware.
- gRPC como contrato principal entre sistemas (SGD backend, `tramitedoc-gui`, otros servicios).

## 2. Arquitectura objetivo

### 2.1 Workspace

Mismo estilo que `einvoice-svc`: un workspace con crates de dominio puros y servicios que los
componen.

```
tramitedoc-agent/
├── Cargo.toml                     # workspace
├── proto/tramitedoc/v1/           # contratos gRPC (buf)
│   ├── common.proto               # DocumentSource, StoredFile, Document, Rect
│   ├── system.proto               # versión y modo (salud: grpc.health.v1)
│   ├── certificates.proto         # listar, detalle (solo escritorio)
│   ├── signing.proto              # firma estándar, visto bueno, numerador, membrete
│   ├── documents.proto            # listar firmas, validar
│   ├── desktop.proto              # abrir, leer, convertir, carpetas, equipo (solo escritorio)
│   └── admin.proto                # API keys, auditoría (solo modo servidor)
├── contracts/ws/                  # contrato WebSocket congelado (fixtures del agente Python)
├── testdata/                      # PKI de prueba, PDFs de entrada y corpus golden
├── crates/
│   ├── td-domain/                 # entidades, errores, PUERTOS (traits). Sin I/O.
│   ├── td-proto/                  # tipos y stubs generados desde proto/ (servidor y clientes)
│   ├── td-application/            # casos de uso; dependen solo de td-domain
│   ├── td-pades/                  # motor PAdES: PDF incremental, CMS, DSS. Sin red ni disco.
│   ├── td-stamp/                  # sellos visibles (vector, membrete, visto bueno)
│   ├── td-x509/                   # cadenas, TSL INDECOPI (parser), utilidades DER
│   └── adapters/
│       ├── td-ws/                 # inbound: WebSocket JSON (compatible con el protocolo actual)
│       ├── td-grpc/               # inbound: tonic
│       ├── td-http/               # inbound: REST axum (compatibilidad, modo servidor)
│       ├── td-certstore-windows/  # outbound: CNG / CAPI (crate `windows`)
│       ├── td-certstore-macos/    # outbound: Keychain (`security-framework`)
│       ├── td-pkcs12/             # outbound: firmante .pfx/.p12 en memoria
│       ├── td-dnie/               # outbound: PC/SC (`pcsc`), detección de versión
│       ├── td-net/                # outbound: TSA, OCSP, CRL, AIA, TSL, descargas
│       ├── td-os/                 # outbound: abrir archivos/carpetas, LibreOffice, sesión Windows
│       └── td-postgres/           # outbound: API keys y auditoría (`sqlx`)
└── services/
    ├── tramitedoc-agent/          # binario de escritorio: WS + gRPC local
    └── tramitedoc-api/            # binario servidor: gRPC + REST + Postgres
```

Separar el binario de escritorio del de servidor evita que el instalador de Windows cargue con
Postgres, JWT y Zitadel, y reduce la superficie de ataque del agente local.

### 2.2 Puertos principales (`td-domain`)

| Puerto                            | Responsabilidad                                    | Adaptadores                   |
| --------------------------------- | -------------------------------------------------- | ----------------------------- |
| `CertificateStore`                | Enumerar certificados con clave privada utilizable | Windows, macOS, DNIe |
| `Signer`                          | **Firmar un digest** (nunca exponer la clave)      | Los mismos + PKCS#12 (`.pfx`) |
| `Timestamper`                     | Obtener un token RFC 3161                          | `td-net` (HTTP)               |
| `RevocationSource`                | OCSP, CRL y certificados intermedios por AIA       | `td-net`                      |
| `TrustList`                       | ¿El emisor está acreditado por INDECOPI?           | `td-net` + cache              |
| `DocumentSource` / `DocumentSink` | Leer y escribir PDF (disco, URL, base64)           | `td-os`, `td-net`             |
| `DocumentOpener`                  | Abrir archivo o carpeta con la app del SO          | `td-os`                       |
| `PdfConverter`                    | Convertir ofimática a PDF                          | `td-os` (LibreOffice)         |
| `ApiKeyRepository`, `AuditLog`    | Modo servidor                                      | `td-postgres`                 |
| `Clock`                           | Hora inyectable para pruebas                       | sistema / fijo                |

Regla: `td-domain`, `td-application`, `td-pades` y `td-stamp` **no dependen** de `tokio`, `tonic`,
`axum`, `sqlx` ni de APIs del SO. Eso permite probar la firma completa con un `Signer` en memoria.

### 2.3 Comunicación

```
SGD web (navegador) ──WebSocket JSON──► tramitedoc-agent (local)
tramitedoc-gui (Tauri) ──gRPC (tonic)──► tramitedoc-agent (local)
SGD backend ──gRPC──► tramitedoc-api (servidor)   [REST se mantiene por compatibilidad]
```

- **El navegador sigue usando WebSocket.** Un navegador no habla gRPC nativo; gRPC-Web contra
  `localhost` añade complejidad (CORS, proxy) sin beneficio. El adaptador `td-ws` traduce el JSON
  actual a los mismos casos de uso.
- **gRPC para todo lo demás.** La GUI de Tauri ya es Rust en su lado nativo, así que puede usar un
  cliente `tonic` directo y compartir los tipos generados.
- **REST queda congelado**: se mantiene mientras el SGD backend migra a gRPC y luego se depreca.

## 3. Fases

Estimación para **una persona**. Con dos personas, las fases 1–2 y la fase 3 pueden avanzar en
paralelo porque `td-pades` no depende de los adaptadores.

### Fase 0 — Preparación (1 semana)

- Congelar el contrato WebSocket: grabar request/response reales de los 14 comandos como fixtures.
- Armar el **corpus golden**: PDFs firmados por la versión Python en todos los casos (DNIe,
  certificado de software, con y sin TSA, membrete, visto bueno, firmas múltiples, PDFs con
  formularios, PDFs ya firmados, PDF/A, PDFs "rotos" que hoy pyHanko acepta).
- Escribir los `.proto` y configurar `buf` (lint + breaking change detection en CI).
- Esqueleto del workspace, CI con matriz Windows / macOS / Linux, `cargo deny`, `clippy`.

**Salida:** contratos versionados y un corpus contra el cual medir cada fase.

**Estado (2026-11-04):** hecho, excepto los casos que requieren hardware o documentos reales.

- Contrato WebSocket: 60 casos en `contracts/ws/cases/` (15 comandos, errores y casos borde),
  capturados del dispatcher real. Ver `contracts/ws/README.md`.
- Corpus golden: 17 PDFs firmados con pyHanko en `testdata/golden/`, generados con una PKI de
  prueba. Pendientes: DNIe, almacenes del SO, TSA real y PDFs reales del SGD
  (`testdata/README.md`).
- `.proto` en `proto/tramitedoc/v1/` con `buf lint` (STANDARD) y `buf breaking` en los PR.
- Workspace Rust compilando (`crates/`, `services/`) y CI en `.github/workflows/rust.yml`:
  fmt, clippy, tests en Linux/macOS/Windows, buf y cargo-deny.

### Fase 1 — Núcleo y adaptadores sin criptografía (2 semanas)

- `td-domain`, `td-application`, configuración, `tracing` con el mismo formato de logs.
- `td-ws` compatible byte a byte con el protocolo actual (`status`, `action`, `error`, `message`).
- `td-grpc` con `system.proto`, `tonic-health` y reflection.
- Comandos: `health_check`, `list_sign_apps`, `download_and_open`, `open_base64_doc`, `read_file`,
  `download_to_temp`, `open_folder`, `convert_to_pdf`.
- Watchdog de sesión de Windows (liberar el puerto en cambio de usuario) y reintento de bind.

**Salida:** el SGD web funciona contra el agente Rust para todo lo que no sea firmar.

**Estado (2026-11-04):** implementada; falta probarla en un Windows real y contra el SGD.

- Comandos: `health_check`, `get_machine_info`, `list_sign_apps`, `download_and_open`,
  `open_base64_doc`, `read_file`, `download_to_temp`, `open_folder`, `convert_to_pdf`. Los de
  firma y certificados responden `handler_error` con un mensaje explícito hasta su fase.
- Contrato: los 20 fixtures de fase 1 se reproducen contra el agente Rust ensamblado (descargas
  HTTP y archivos reales) y coinciden con el agente Python
  (`services/tramitedoc-agent/tests/contract_phase1.rs`).
- WebSocket de punta a punta: formato JSON idéntico (separadores de Python), orden de respuestas,
  mensajes de hasta 20 MiB, `Origin` y rutas. gRPC: token, `SystemService` y `DesktopService`,
  health y reflection.
- Windows: instancia única, watchdog de sesión, `ShellExecute` y Word por COM. Compilan para
  `x86_64-pc-windows-msvc`, pero **no se ejecutaron en Windows** todavía (el CI corre los tests
  en `windows-latest`; la parte de sesión y Word requiere prueba manual).

Diferencias **intencionales** con el agente Python:

| Tema | Python | Rust |
|---|---|---|
| Escucha | `0.0.0.0:8765` | `127.0.0.1:8765` y `[::1]:8765` |
| `Origin` | no se valida | lista `allowed_origins` en `config.json`; vacía = cualquiera (con advertencia) |
| Rutas | `..` permitía salir de `documents_path` | `Ruta no permitida: "..."` |
| `convert_to_pdf` con LibreOffice | salida `conv_temp_<nombre>.pdf` | `<nombre>.pdf` (igual que con Word) |
| MAC en `get_machine_info` | `uuid.getnode()` (a veces aleatoria) | primera MAC universal del equipo |
| gRPC local | no existe | `127.0.0.1:8766`, token en `<estado>/grpc-token` (permisos `0600`) |

Configuración nueva en `config.json` (el agente Python la ignora): `grpc_port` (0 = desactivado) y
`allowed_origins`. **Antes de producción** hay que poner en `allowed_origins` los orígenes del SGD.

### Fase 2 — Certificados y DNIe (2–3 semanas)

- `CertificateStore` + `Signer` para Windows (CNG y CAPI), macOS (Keychain), PKCS#11 y DNIe
  (v1/v2 por CNG/CAPI, v3 con controladores RENIEC).
- `td-x509` + TSL INDECOPI con la misma lógica de 3 niveles, cache de 24 h y _fail-open_.
- Comandos: `list_certificates`, `certificate_details`.

**Salida:** se listan y se "firman digests" con cada tipo de certificado en las 3 plataformas.

**Estado (2026-11-04):** implementada. Falta probarla con un DNIe físico y con el minidriver de
RENIEC en Windows.

- `td-x509` (sin I/O): parseo, RFC 4514 idéntico a `cryptography`, DNI, filtros de firma, modelos
  de cada almacén y TSL. `tests/python_parity.rs` lo compara contra los valores que produce el
  **código real del agente Python** para 7 certificados de prueba (`testdata/pki/expected.json`).
- `td-dnie`: lectura V1/V2 y firma por APDU (VERIFY PIN, MSE SET con respaldo DST→AT, PSO:CDS),
  con PC/SC en modo exclusivo. Se prueba contra una tarjeta simulada que firma con RSA de verdad.
- `td-certstore-macos`: Keychain con firma *Digest* RSA y ECDSA. La prueba crea un keychain
  temporal, importa la PKI de prueba, firma y verifica (CI macOS).
- `td-certstore-windows`: almacén MY, CNG (con PIN de tarjeta) y CAPI, y foco para el diálogo de
  PIN. La prueba importa la PKI de prueba en el almacén del runner, firma y verifica (CI Windows).
- `td-pkcs12`: firmante `.pfx`/`.p12` (AES y 3DES/RC2; RSA, P-256 y P-384), que usará la fase 3
  para `pfx_url`.
- `td-net`: TSL de INDECOPI con caché de 24 h, caché negativa de 5 min y fail-open.
- WebSocket `list_certificates` y `certificate_details`: los 10 fixtures de certificados
  coinciden con el agente Python. gRPC `CertificateService` (con `issuer_accredited` según la TSL).

Decisiones y diferencias con el agente Python:

- **PKCS#11 queda fuera**: el agente Python no lo usa (`pkcs11_available()` no se llama desde
  ningún lado). Se puede agregar como otro `CertificateStore` si aparece un token que no tenga
  minidriver.
- **DNIe por PC/SC también en Linux** (en Python solo funcionaba en macOS: `pyscard` solo se
  instala en darwin). Requiere `pcscd`.
- **Sin certificado sintético**: si el DER del DNIe no se puede leer, es un error. Python firmaba
  con un certificado inventado.
- **CAPI**: se invierte la firma (little-endian) y no se cae a SHA-1/MD5 (ver
  `contracts/ws/README.md`).
- El algoritmo de digest se respeta en todos los firmantes. Python usaba siempre SHA-256 en el
  DNIe y en CNG.
- Seguridad de dependencias: se actualizó a `p256`/`p384` 0.14 (`crypto-bigint` 0.7). Queda una
  excepción documentada en `deny.toml` para el Marvin Attack de `rsa` 0.9, porque no hay versión
  estable corregida y el agente solo firma, sin descifrar. Revisar al salir `rsa` 0.10.
- MSRV corregido a **1.88**: el código usa *let chains*.

### Fase 3 — Firma PAdES B-B / B-T y sellos visibles (4–6 semanas)

La fase más larga y la más crítica.

- `td-pades`: actualización incremental, campo de firma, `ByteRange` con placeholder,
  `SignedData` CMS (`cms`, `x509-cert`) con atributos firmados PAdES, sellado de tiempo RFC 3161.
- `td-stamp`: sellos vector, membrete y visto bueno; fuentes embebidas con subset; logo.
  Evaluar reutilizar `sunat-pdf` (canvas y fuentes) de `einvoice-svc`.
- Comandos: `sign_document`, `sign_membrete_document`, `list_document_signatures`.

**Salida:** las firmas del corpus golden validan en Adobe Acrobat, en el validador de FirmaPerú y
en pyHanko, y los sellos coinciden visualmente con la versión Python.

**Estado (2026-11-05):** implementada y validada con pyHanko. Falta validar en Adobe Acrobat y en
FirmaPerú, y probar con un DNIe físico.

- `td-pades` (sin I/O): lectura con `lopdf` (solo lectura), revisión incremental escrita a mano
  (xref clásica con `/Prev`, como forzaba Python por Firma ONPE), `ByteRange`, CMS CAdES-BES
  (`content-type`, `message-digest`, `signing-certificate-v2`; sin `signing-time`, como exige
  PAdES) y token RFC 3161 como atributo no firmado. Una revisión por página firmada.
- `td-stamp` (sin I/O): cajas de los sellos estándar, V°B° (apilado y slots `vb_orden`),
  numerador y membrete; puerto fiel de `textwrap.wrap`; apariencias con Helvetica estándar (como
  Python) y logo reescalado a 6 px/pt.
- `td-net`: cliente TSA RFC 3161 (verifica digest y nonce del token).
- Comandos `sign_document`, `sign_membrete_document`, `list_document_signatures`; gRPC
  `SigningService.SignDocument` y `DocumentService.ListSignatures`.

Verificación:

- **pyHanko valida todo lo que firma Rust**: el corpus completo (RSA y ECDSA, firmas
  encadenadas, formularios, página rotada, texto con tildes) y PAdES-B-T con una TSA real. El CI
  repite la validación sobre los 17 PDFs que firma la prueba de contrato.
- **Paridad con Python**: textwrap, líneas y las 240 cajas de `scripts/fase0/stamp_expected.py`
  coinciden **exactamente** (incluido el ancho del V°B°, que Python mide con FreeType; la
  aproximación con métricas TTF tiene un error máximo teórico de 1,25 pt, en la práctica 0).
- **Contrato**: los 28 casos de firma y listado coinciden, incluidos los `/Rect`, la "Ubicación"
  de auditoría y los V°B° apilados (excepto las diferencias intencionales de abajo).
- **Visual**: los sellos estándar, V°B° apilados, membrete y numerador renderizados se ven
  iguales a los de Python.

Diferencias intencionales:

- **PAdES-B-T sin LTV**: con TSA, Python intentaba incrustar LTV y, si no podía validar la
  cadena, no firmaba. Rust firma B-T; LTV llega en la fase 4.
- **PDF con xref dañada**: se rechaza con un mensaje propio, en vez de firmar un archivo que
  otros lectores no pueden abrir.
- **Sin sello PNG de respaldo**: Python dibujaba un PNG si fallaba el sello vectorial; en Rust el
  sello vectorial no depende de nada externo (la fuente para medir va incrustada).
- gRPC: el PFX y el logo en bytes todavía no se aceptan (solo por URL o ruta).

### Fase 4 — LTV (B-LT) y validación (3–4 semanas)

- Construcción de cadena (AIA), OCSP, CRL y diccionario DSS.
- Validación: integridad, cadena de confianza, revocación, cobertura del documento.
- Comando: `validate_document`.

**Salida:** `validate_document` devuelve los mismos estados que hoy para todo el corpus.

**Estado (2026-11-05):** implementada. Falta probarla con cadenas reales de RENIEC y una TSA
acreditada (con sus OCSP/CRL en línea), y en Adobe Acrobat.

- **Validación** (`td-pades::validate`): por cada firma calcula integridad (digest de los
  `ByteRange` contra `messageDigest`), firma criptográfica (RSA o ECDSA sobre los atributos
  firmados), cobertura (archivo, revisión o parcial; el hueco sin firmar debe ser exactamente
  `/Contents`), cadena hasta una raíz de confianza (completándola por AIA), revocación
  (primero el DSS incrustado, después OCSP y CRL en línea) y sello de tiempo.
- **Raíces de confianza**: las CAs de la **TSL de INDECOPI** más las que liste `trust_anchors`
  en `config.json`. pyHanko usaba el almacén del sistema, donde no están las CAs peruanas.
- **PAdES-B-LT** (`td-pades::ltv`): con TSA, después de firmar se incrusta un `/DSS` con las
  cadenas (firmante y TSA) y un OCSP o una CRL por cada certificado que no es raíz. Si falta
  información de revocación, no se declara B-LT y se entrega B-T.
- `td-x509`: verificación de firmas, OCSP (solicitud, respuesta y firma del respondedor), CRL y
  construcción de cadenas. `td-net`: AIA, CRL y OCSP por HTTP.
- WebSocket `validate_document` (mismo formato que Python) y gRPC `DocumentService.ValidateDocument`
  (con `intact`, `signature_valid`, `trusted`, `coverage`, `revocation`, `timestamp` y `has_ltv`).

Verificación:

- **Corpus golden de pyHanko**: todas sus firmas validan y son de confianza con la CA de prueba,
  con la cobertura correcta.
- **Contrato**: los 6 casos de `validate_document` coinciden con Python sobre los PDFs firmados
  por Rust, salvo el alterado, que ahora **se detecta**.
- **Revocación y LTV** con una PKI de prueba que tiene intermedia, AIA, OCSP y CRL
  (`scripts/fase0/make_ltv_pki.py`): la intermedia se descarga por AIA, el certificado revocado
  invalida la firma, y el PDF con DSS valida **sin red**.
- **pyHanko valida nuestro PDF B-LT usando solo el DSS**, con revocación obligatoria
  (`hard-fail`) y sin red. El CI repite esa validación.

Corrige los dos errores de validación del agente Python:

- `crypto_valid` (y por tanto `valid`) exige que el documento no se haya modificado.
- `trust_chain_verified` es `true` solo si hay cadena hasta una raíz de confianza.

Se mantiene la semántica de Python en lo demás: `valid` no exige confianza en la cadena (eso va
en `trust_chain_verified`), y un PDF sin firmas responde `valid: true` en el WebSocket. En gRPC
`valid` es falso si no hay firmas, como dice `documents.proto`.

Configuración nueva en `config.json`: `trust_anchors` (rutas a certificados PEM o DER), `ltv`
(por defecto `true`) y `validation_online` (por defecto `true`; en `false` solo se usa lo que
trae el PDF).

### Fase 5 — Modo servidor (2 semanas)

- `tramitedoc-api`: gRPC (`signing`, `documents`, `admin`) + REST compatible.
- `td-postgres`: API keys, dominios permitidos, auditoría (reutilizar el patrón de
  `einvoice-api/security/api_keys.rs`). Migraciones con `sqlx`.
- Autenticación: API key por metadata gRPC y JWT de Zitadel para administración.

**Salida:** el SGD backend puede firmar por gRPC; los clientes REST siguen funcionando.

**Estado (2026-11-05):** implementada. Falta desplegarla junto a la versión Python contra la base
de producción (en una copia) y probar gRPC detrás del proxy de producción.

- **`tramitedoc-api`**: REST y gRPC en el **mismo puerto** (8000). gRPC se monta por prefijo de
  servicio, así que cualquier otra ruta sigue respondiendo el 404 JSON de FastAPI. gRPC necesita
  HTTP/2: en claro (h2c) directo, o con un proxy que hable HTTP/2 con el backend. Comandos:
  `serve` (migra al iniciar, como el `entrypoint.sh` actual), `migrate`, `create-key` y
  `list-keys`. Imagen: `docker/Dockerfile.api`.
- **`td-postgres`**: el **mismo esquema** que Python (migraciones copiadas tal cual) y las
  **mismas keys** (`tda_` + 64 hex, SHA-256), así que la versión Rust usa la base actual sin
  migrar datos: las keys emitidas por Python siguen valiendo. sqlx aplica encima las migraciones
  (son idempotentes) y desde ahí las registra. No se adoptó el HMAC con pepper de `einvoice-api`
  para no invalidar las keys existentes; con 256 bits aleatorios, el SHA-256 basta.
- **`td-http`** (axum) reproduce FastAPI: mismos endpoints, cuerpos, códigos y textos (`detail`),
  401 con `WWW-Authenticate` sin credencial, 422 al estilo pydantic (incluidos los mensajes de
  UUID inválido), credencial antes que cuerpo, y `Content-Disposition`/`X-Filename` iguales.
- **gRPC** (`td-grpc::server`): `SigningService` y `DocumentService` con API key en
  `authorization`, `AdminService` con el JWT, `SystemService` con `mode = "api"`, health y
  reflection. En el servidor el documento llega como `content` o `url`; ahora también el PFX y el
  logo pueden ir **en bytes** (también en el escritorio, donde antes era `unimplemented`).
- **Zitadel** (`td-net::zitadel`): descubrimiento OIDC, JWKS en caché (1 h, recarga ante un `kid`
  nuevo como mucho una vez por minuto), RS/ES 256/384, `iss` exacto, `aud` si se configura el
  client id, rol `admin` en el proyecto, y los mismos textos de error que PyJWT.
- **Firma en memoria** (`Storage::Memory`): el servidor no escribe documentos en disco ni lee rutas
  locales a pedido del cliente (`local_path`, `logo_path`).

Verificación:

- **Contrato REST**: `scripts/fase5/capture_rest.py` ejecuta la app FastAPI real contra un
  PostgreSQL real y congela una sesión de 64 pasos (autenticación, keys, dominios, firmas, errores,
  auditoría, revocación) en `contracts/rest/session.json`. El servidor Rust la repite completa;
  las diferencias están declaradas en `contracts/rest/README.md`.
- **PostgreSQL real** (CI): migraciones encima de una base creada por Python con una key de Python,
  y todo el repositorio.
- **gRPC de punta a punta** en el puerto de la API, y **pyHanko** valida los PDFs firmados por el
  servidor.

Corrige del agente Python:

- **Sin `ZITADEL_PROJECT_ID` no se verificaba el rol: cualquier usuario de la organización era
  administrador.** Ahora la administración queda cerrada (500) hasta configurarlo.
- `POST /api/admin/keys` ignoraba `check_domains` y `expires_at`: la key quedaba sin restricciones.
- El servidor leía `logo_path` de su propio disco a pedido del cliente; ahora se ignora.
- `LOGO_URL` y `TSA_URL` del entorno no se usaban en la API REST; ahora sí (con `TSA_URL`, las
  firmas salen PAdES-B-T, o B-LT si `LTV` está activo y hay revocación completa).
- Los dominios permitidos se comparaban sensibles a mayúsculas contra un host en minúsculas; ahora
  se guardan en minúsculas.

Pendiente de decidir: los dominios permitidos solo se aplican a `pfx_url` (como en Python). La URL
del documento y la del logo pueden apuntar a cualquier host, incluida la red interna del servidor
(SSRF para quien tenga una API key).

### Fase 6 — Empaquetado y salida a producción (1–2 semanas)

- Instalador Windows (Inno Setup actual), firma de código del `.exe`, notarización en macOS.
- Publicación en R2 **con los mismos nombres** (`v<versión>/tramitedoc-agent.exe`, `latest.json`).
- Beta con un grupo reducido de usuarios conviviendo con la versión Python; plan de rollback
  (volver a publicar el binario Python en `latest.json`).

**Estado (2026-11-05):** el empaquetado y la publicación están listos (`docs/release.md`); faltan
los secretos de firma de código en GitHub, la primera beta y la validación en equipos reales.

- `release-rust.yml` (tags `v2.*`): agente para Windows, macOS arm64/x86_64 (el x86_64 ya no
  necesita el runner propio) y Linux amd64/arm64 sobre Ubuntu 22.04 (glibc 2.35); instalador de
  Windows; imagen `ghcr.io/<owner>/tramitedoc-api`. En PRs compila y empaqueta sin publicar.
- **Canales**: una pre-release solo actualiza `beta.json`; una estable, también `latest.json`.
  `promote.yml` apunta un canal a cualquier versión publicada (rollback a la 1.1.8 incluido).
  `release.yml` (Python) queda limitado a los tags `v1.*`.
- **Instalador**: el mismo `installer.iss` (mismo `AppId`, se instala encima en los dos
  sentidos) con `/DAgentFlavor=rust`: sin regla de firewall (el agente escucha en loopback) y
  sin exclusión de antivirus (era por PyInstaller); se quitan las que dejó la 1.x.
- `.exe` sin consola, con icono y VERSIONINFO (`build.rs`). Versión del workspace: `2.0.0-beta.1`.
- Firma de código: eSigner (Windows) y Developer ID + notarización (macOS) cuando existen los
  secretos; obligatoria en versiones estables.

**Total estimado: 15–20 semanas para una persona** (≈ 3 meses con dos personas).
Es más que la estimación inicial porque incluye gRPC, el modo servidor separado y el empaquetado.

## 4. Puntos donde hay que tener cuidado

### 4.1 Seguridad (corregir en la reescritura)

- **El WebSocket escucha en `0.0.0.0` y no valida `Origin`** (`server.py`, `_bind_with_retry`).
  Cualquier equipo de la red, o cualquier página abierta en el navegador, puede invocar
  `read_file`, `sign_document`, etc. La versión Rust debe escuchar en `127.0.0.1` y aceptar solo
  orígenes en una lista blanca configurable. Coordinar con el SGD antes de activarlo.
- El gRPC local también debe escuchar solo en `127.0.0.1` y exigir un token de sesión.
- Limitar `read_file`, `open_folder` y `download_to_temp` a carpetas permitidas (evitar path traversal).
- Mantener el tamaño máximo de mensaje (hoy 20 MB) explícito en WS y gRPC.
- **`validate_document` acepta PDFs alterados** (hallazgo de la fase 0): ignora `intact` y `valid`
  de pyHanko, y marca `trust_chain_verified: true` aunque la cadena no se construya. La versión
  Rust reporta `intact`, `signature_valid` y `trusted` por separado (`documents.proto`). Conviene
  corregirlo también en Python.

### 4.2 Compatibilidad

- El formato de respuesta WebSocket **debe ser idéntico** (viene del agente Go original y lo
  consume `useAgentWebSocket` del SGD). Usar los fixtures de la fase 0 como tests de contrato.
- Nombres de binarios y `latest.json` en R2: `scripts/fetch-agent.ps1` de `tramitedoc-gui`
  depende de ellos.
- Puerto `8765` por defecto y variables de configuración actuales.
- Preservar el comportamiento ante fallas de TSA: hoy, si la TSA no responde, la firma no debe
  perderse (ver comentario en `pdf_signer.py` sobre `validation_context`). Definir y documentar si
  cae a B-B o falla. Fase 0: con TSA configurada y una cadena que no se puede validar, hoy la firma
  **falla por completo** (caso `sign_document-tsa`).
- La documentación de la API WebSocket no coincide con el código (`year` vs `subfolder`,
  `get_machine_info`, `local_path`, `vb_orden`, `tsa_url`, `client_*`). Manda el código; ver
  `contracts/ws/README.md`.
- Cada página firmada es una **firma distinta** (`FirmaDigital1..N`), no un sello repetido.

### 4.3 PDF y PAdES

- **Nunca reescribir revisiones anteriores**: solo actualización incremental. Reescribir el PDF
  invalida firmas previas.
- Soportar tablas xref clásicas, xref streams y object streams; PDFs cifrados y con formularios.
- PDFs malformados: pyHanko es tolerante; `lopdf` puede no serlo. Decidir con el corpus qué se
  repara y qué se rechaza con un error claro.
- Tamaño del placeholder `/Contents`: debe alcanzar para la cadena completa + token TSA + LTV.
- CMS: los `SignedAttributes` se codifican en DER con el SET ordenado; incluir
  `signing-certificate-v2`, `message-digest` y `content-type` correctos, o Adobe marca la firma
  como inválida.
- Sellos: subset de fuentes con `ToUnicode` (tildes y ñ), y las mismas posiciones que calcula
  `stamper/injector.py`.

### 4.4 Certificados y hardware

- La clave del DNIe **nunca sale de la tarjeta**: el puerto `Signer` firma digests; toda la
  arquitectura debe asumir firma remota (también facilita HSM o firma en la nube después).
- CNG/CAPI y PC/SC son bloqueantes y pueden abrir diálogos de PIN: ejecutar en
  `spawn_blocking` / hilo dedicado y considerar el apartment COM y la ventana padre del diálogo.
- Diferencias DNIe v1/v2 frente a v3 (controladores RENIEC) y lectores PC/SC en macOS.
- Watchdog de sesión de Windows (cambio rápido de usuario): portar la lógica actual.

### 4.5 Red

- Redes institucionales con proxy y bloqueo de dominios (la TSL de INDECOPI ya sufre esto).
  `reqwest` lee el proxy del sistema (registro de Windows, System Configuration de macOS) con la
  feature `system-proxy`, que está activada (corrección hecha en la fase 1; la versión anterior de
  este plan decía lo contrario).
- Raíces TLS: almacén del SO **y** raíces de Mozilla (`rustls-tls-native-roots` +
  `rustls-tls`), equivalente a `certifi` + `load_default_certs()`. Si hay proxies con
  inspección TLS cuya CA solo está en el almacén del SO, ya queda cubierto.
- Timeouts cortos y _fail-open_ donde hoy existe (TSL), con logs claros.

### 4.6 Arquitectura

- No filtrar tipos de `tonic`, `axum` o `serde_json` hacia `td-domain`: los adaptadores traducen.
- Un error de dominio por caso de uso, mapeado a códigos WS, gRPC (`Status`) y HTTP en cada adaptador.
- Valorar extraer piezas compartidas con `einvoice-svc` (PDF, X.509, telemetría, API keys) a un
  repositorio de crates comunes solo cuando haya un segundo uso real.

## 5. Estrategia de pruebas

- **Unitarias** en `td-pades` y `td-stamp` con un `Signer` en memoria y `Clock` fijo (resultados
  deterministas, comparables byte a byte).
- **Contrato**: fixtures WS de la fase 0 y `buf breaking` para los `.proto`.
- **Golden**: cada PDF del corpus se firma con Rust y se valida con pyHanko, Adobe y FirmaPerú.
- **Hardware**: pruebas manuales documentadas por plataforma con DNIe y certificados de software
  (no automatizables en CI).
- **Paralelo**: durante la beta, comparar resultados de `validate_document` entre ambas versiones.

## 6. Decisiones pendientes

- ¿Qué hacer con un PDF malformado que hoy se firma? (reparar / rechazar)
- Ante falla de TSA: ¿B-B o error?
- ¿Cuándo se depreca REST para el SGD backend?
- ¿Lista blanca de orígenes del WebSocket: fija en el binario o configurable por institución?

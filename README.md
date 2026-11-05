# tramitedoc-agent

Firma digital de documentos PDF (PAdES) para el SGD del Gobierno Regional de Ayacucho. Un
workspace de Rust con dos binarios:

- **`tramitedoc-agent`**: agente de escritorio. Lo usa el SGD web por WebSocket
  (`ws://localhost:8765`) para firmar con el **DNIe**, con certificados del almacén de Windows o
  del Keychain de macOS, o con un `.pfx`; también abre, descarga y convierte documentos. Expone
  además gRPC local para programas del equipo, como la app de escritorio **Firma GRA**
  (`tramitedoc-gui`).
- **`tramitedoc-api`**: servidor de firma con `.pfx` para el backend del SGD. API REST y gRPC en
  el mismo puerto, con API keys, dominios permitidos y auditoría en PostgreSQL.

Las versiones 1.x (Python) viven en el repositorio `tramitedoc-agent-py`; esta es la **2.x**. El
protocolo WebSocket y la API REST son los mismos de la 1.x (contratos verificados en
`contracts/`), así que los clientes no cambian.

## Documentación

| Documento | Contenido |
| --- | --- |
| [`docs/api-websocket.md`](docs/api-websocket.md) | Comandos del agente, configuración y rutas. |
| [`docs/api-rest.md`](docs/api-rest.md) | API REST del servidor, variables de entorno y administración. |
| [`docs/integracion-sgd.md`](docs/integracion-sgd.md) | Cómo integra el SGD los dos modos. |
| [`docs/release.md`](docs/release.md) | Publicación, canales beta/latest, rollback, firma de código y checklist de la beta. |
| [`docs/exclusiones-tramitedoc.html`](docs/exclusiones-tramitedoc.html) | Guía de soporte para antivirus de terceros. |
| [`proto/tramitedoc/v1`](proto/tramitedoc/v1) | Contratos gRPC. |
| [`contracts/`](contracts) | Contratos WebSocket y REST congelados, y diferencias con la 1.x. |
| [`docs/bruno`](docs/bruno) | Colecciones de requests (servidor y agente). |

## Requisitos

- Rust estable (MSRV 1.88). `protoc` no hace falta: viene incluido en el build.
- **Linux**: `libpcsclite-dev` (DNIe por PC/SC) para compilar el agente; `pcscd` para usarlo.
- **macOS**: nada adicional (PC/SC y Keychain vienen con el sistema).
- **Windows**: Windows SDK (lo trae Visual Studio Build Tools) para el icono del `.exe`, e
  [Inno Setup 6](https://jrsoftware.org/isdl.php) para el instalador. DNIe v3 requiere los
  controladores de RENIEC.
- Servidor: PostgreSQL 16 (o Docker).

## Uso

```bash
make help            # todos los objetivos
make run             # agente de escritorio
make api             # servidor (levanta PostgreSQL con Docker y lee .env)
make check           # formato, clippy y pruebas, como la CI
make build           # agente en release → dist/
make installer-windows   # instalador (en Windows; SIGN=1 firma con eSigner)
```

`installers/<so>/` tiene el instalador de Windows (Inno Setup), la firma de código y la
instalación local por sistema (`make install-<so>`). `scripts/` solo guarda lo que publica la CI:
`install.sh`/`uninstall.sh` (instalación remota) y `release/` (manifiestos de R2).

El agente crea su `config.json` la primera vez (Windows:
`%LOCALAPPDATA%\Tramitedoc\config.json`; macOS: `~/Library/Application Support/tramitedoc/`;
Linux: `~/.config/tramitedoc/`). Campos y rutas de logs y logos:
[`docs/api-websocket.md`](docs/api-websocket.md#configuración).

El servidor se configura con variables de entorno (`.env.example`); ver
[`docs/api-rest.md`](docs/api-rest.md).

```bash
cp .env.example .env
docker compose up -d --build    # PostgreSQL + tramitedoc-api en :8000
```

## Arquitectura

Hexagonal: el dominio y los casos de uso no dependen de la red, el disco, el sistema operativo
ni los frameworks; los adaptadores implementan sus puertos.

```
crates/
├── td-domain/          entidades, errores y PUERTOS (traits). Sin I/O.
├── td-application/     casos de uso: firma, validación, certificados, escritorio, servidor
├── td-pades/           motor PAdES: revisión incremental, CMS, sello de tiempo, DSS/LTV, validación
├── td-stamp/           sellos visibles (firma, visto bueno, numerador, membrete)
├── td-x509/            certificados, cadenas, OCSP/CRL, TSL de INDECOPI, DER
├── td-proto/           código generado desde proto/
├── td-legacy-json/     JSON de firmas y validación de la 1.x (compartido por td-ws y td-http)
└── adapters/
    ├── td-ws/                  entrada: WebSocket JSON (protocolo del SGD web)
    ├── td-grpc/                entrada: gRPC (escritorio y servidor)
    ├── td-http/                entrada: API REST del servidor (axum)
    ├── td-certstore-windows/   salida: almacén MY (CNG/CAPI)
    ├── td-certstore-macos/     salida: Keychain
    ├── td-dnie/                salida: DNIe por PC/SC (v1/v2 y v3 con CAN)
    ├── td-pkcs12/              salida: .pfx/.p12 en memoria
    ├── td-net/                 salida: descargas, TSA, OCSP/CRL/AIA, TSL, JWT de Zitadel
    ├── td-os/                  salida: archivos, abrir con el SO, LibreOffice/Word, sesión de Windows, aleatoriedad
    └── td-postgres/            salida: API keys, dominios y auditoría (sqlx)
services/
├── tramitedoc-agent/   binario de escritorio
└── tramitedoc-api/     binario servidor
```

Reglas: el núcleo (`td-domain`, `td-application`, `td-pades`, `td-stamp`, `td-x509`) no hace
E/S y solo depende hacia adentro; un adaptador nunca depende de otro; los binarios son la raíz de
composición. La CI lo verifica (job *Arquitectura hexagonal*).

La clave privada nunca sale del dispositivo: el puerto `Signer` firma digests, así que el motor
PAdES funciona igual con el DNIe, el almacén del SO o un `.pfx`.

### Firmas

- PAdES-B-B; con TSA, **B-T**; con TSA y revocación disponible, **B-LT** (cadenas, OCSP y CRL en
  un `/DSS`). Si falta información de revocación, se entrega B-T.
- Cada página firmada es una firma distinta, en una revisión incremental propia: nunca se
  reescriben revisiones anteriores.
- La validación revisa integridad, firma, cobertura, cadena hasta las CAs de la TSL de INDECOPI
  (más `trust_anchors`), revocación y sello de tiempo.

### Seguridad

- El agente escucha **solo en loopback**; `allowed_origins` restringe qué páginas web pueden
  conectarse. gRPC local exige un token de sesión que solo el usuario puede leer.
- `read_file`, `open_folder` y demás operaciones de archivos quedan dentro de `documents_path`.
- El servidor no escribe documentos en disco ni lee rutas locales a pedido del cliente; las API
  keys se guardan como SHA-256 y la administración exige rol `admin` en Zitadel
  (`ZITADEL_PROJECT_ID` obligatoria).

## Pruebas

```bash
cargo test --workspace
```

- **Contratos**: `contracts/ws/cases/*.json` (65 casos del WebSocket) y
  `contracts/rest/session.json` (64 pasos de la API REST), capturados de la 1.x. Las diferencias
  intencionales están en los README de cada carpeta.
- **Referencia de firmas**: `testdata/test/out/` (los 17 casos firmados con la PKI de prueba de
  `testdata/test/pki/`); el validador la comprueba en la CI.
- **Almacenes reales** en la CI: Keychain temporal (macOS) y almacén MY con la PKI de prueba
  (Windows).
- **PostgreSQL**: `TD_TEST_DATABASE_URL=postgres://... make test-db` (la base se borra).
- **Reporte de firma** (a pedido, nunca en la CI): `make test-sign` firma los 17 casos con la PKI de
  prueba y los compara con `testdata/test/out/` (resultado en `target/test-sign/`);
  `make test-sign UPDATE=1` actualiza la referencia.
- **Certificados reales** (a pedido, nunca en la CI): `TD_REAL_PFX_PASSWORD=… make test-real` firma todos
  los casos con los `.pfx` de `testdata/real/certs/` y deja los PDF, el esperado al lado y un
  `REPORT.md` en `testdata/real/out/` (todo ignorado por git). Ver
  [`testdata/real/README.md`](testdata/real/README.md).

## Publicación

Tags `v2.*` → `release-rust.yml`: binarios para Windows, macOS y Linux, instalador de Windows e
imagen del servidor, publicados en R2 (`v<versión>/…`, `beta.json`, `latest.json`) y en GHCR. Los
nombres de los archivos en R2 son los que esperan `scripts/install.sh` y
`tramitedoc-gui/scripts/fetch-agent.ps1`: no cambiarlos sin actualizar esos scripts. Detalle en
[`docs/release.md`](docs/release.md).

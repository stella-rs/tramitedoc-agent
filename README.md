<p align="center"><img src="docs/logo.png" alt="Tramitedoc" width="96"></p>

# tramitedoc-agent

Firma digital de documentos PDF (PAdES) para el SGD de Stella y de cada entidad que lo use: el
**agente de escritorio** y el **motor de firma** en Rust.

- **`tramitedoc-agent`**: se instala en cada PC. Lo usan el SGD y los demás sistemas web por
  WebSocket (`ws://localhost:8765`) para firmar con el **DNIe**, con certificados del almacén de
  Windows o del Keychain de macOS, o con un `.pfx`; también abre, descarga y convierte documentos.
  Expone además gRPC local para programas del equipo.
- **Motor de firma** (`crates/td-*`): PAdES, sellos, X.509, TSL y revocación. Lo usa también el
  servidor [`tramitedoc-api`](../tramitedoc-api), que vive en su propio repositorio y depende de
  estos crates por git.

Los tres proyectos: este agente (en cada PC), `tramitedoc-api` (servidor: firma con `.pfx`, API
keys, auditoría) y `tramitedoc-gui` (consola web de administración).

Las versiones 1.x (Python) viven en el repositorio `tramitedoc-agent-py`; esta es la **2.x**. El
protocolo WebSocket es el mismo de la 1.x (contratos verificados en `contracts/ws/`), así que los
clientes no cambian.

## Documentación

| Documento                                                              | Contenido                                                                           |
| ---------------------------------------------------------------------- | ----------------------------------------------------------------------------------- |
| [`docs/api-websocket.md`](docs/api-websocket.md)                       | Comandos del agente, configuración y rutas.                                         |
| [`docs/integracion-sgd.md`](docs/integracion-sgd.md)                   | Cómo integra el SGD el agente y el servidor (`tramitedoc-api`).                     |
| [`docs/release.md`](docs/release.md)                                   | Publicación, canales beta/latest, rollback, firma de código y checklist de la beta. |
| [`docs/exclusiones-tramitedoc.html`](docs/exclusiones-tramitedoc.html) | Guía de soporte para antivirus de terceros.                                         |
| [`proto/tramitedoc/v1`](proto/tramitedoc/v1)                           | Contratos gRPC.                                                                     |
| [`contracts/ws/`](contracts/ws)                                        | Contrato WebSocket congelado y diferencias con la 1.x.                              |
| [`docs/bruno`](docs/bruno)                                             | Colección de requests del agente.                                                   |

## Requisitos

- Rust estable (MSRV 1.88). `protoc` no hace falta: viene incluido en el build.
- **Linux**: `libpcsclite-dev` (DNIe por PC/SC) para compilar el agente; `pcscd` para usarlo.
- **macOS**: nada adicional (PC/SC y Keychain vienen con el sistema).
- **Windows**: Windows SDK (lo trae Visual Studio Build Tools) para el icono del `.exe`, e
  [Inno Setup 6](https://jrsoftware.org/isdl.php) para el instalador. En Windows el DNIe 3.0
  usa los controladores de RENIEC (almacén de Windows).

**DNIe 3.0 en macOS y Linux:** el agente lo usa por PC/SC con los comandos del manual de APDUs
de RENIEC (applet IAS, PIN de 12 bytes, llave `0x82`, RSA PKCS#1 v1.5 con SHA-256), sin
controlador adicional. Si una tarjeta exige canal seguro (PACE con el CAN), el agente no la
lista y al firmar responde con un mensaje que indica usar Windows.

## Uso

```bash
make help            # todos los objetivos
make run             # agente de escritorio
make check           # formato, clippy y pruebas, como la CI
make build           # agente en release → dist/
make installer/windows   # instalador (en Windows; SIGN=1 firma con eSigner)
```

`installers/<so>/` tiene el instalador de Windows (Inno Setup), la firma de código y la
instalación local por sistema (`make install/<so>`). Los instaladores aceptan `ORIGINS`, `APIS` y
`CONFIRM` (Inno: `/ORIGINS= /APIS= /CONFIRM=`) y escriben la política del equipo
([`docs/api-websocket.md`](docs/api-websocket.md#política-del-equipo)). `scripts/` solo guarda lo que publica la CI:
`install.sh`/`uninstall.sh` (instalación remota) y `release/` (manifiestos de R2).

El agente crea su `config.json` la primera vez (Windows:
`%LOCALAPPDATA%\Tramitedoc\config.json`; macOS: `~/Library/Application Support/tramitedoc/`;
Linux: `~/.config/tramitedoc/`). Campos y rutas de logs y logos:
[`docs/api-websocket.md`](docs/api-websocket.md#configuración).

## Arquitectura

Hexagonal: el dominio y los casos de uso no dependen de la red, el disco, el sistema operativo
ni los frameworks; los adaptadores implementan sus puertos.

```
crates/
├── td-domain/          entidades, errores y PUERTOS (traits). Sin I/O.
├── td-application/     casos de uso: firma, validación, certificados, escritorio
├── td-pades/           motor PAdES: revisión incremental, CMS, sello de tiempo, DSS/LTV, validación
├── td-stamp/           sellos visibles (firma, visto bueno, numerador, membrete)
├── td-x509/            certificados, cadenas, OCSP/CRL, TSL de INDECOPI, DER
├── td-proto/           código generado desde proto/
├── td-legacy-json/     JSON de firmas y validación de la 1.x (td-ws y tramitedoc-api)
└── adapters/
    ├── td-ws/                  entrada: WebSocket JSON (protocolo del SGD web)
    ├── td-grpc/                entrada: gRPC local del escritorio
    ├── td-certstore-windows/   salida: almacén MY (CNG/CAPI)
    ├── td-certstore-macos/     salida: Keychain
    ├── td-dnie/                salida: DNIe por PC/SC (v1, v2 y v3 sin canal seguro)
    ├── td-pkcs12/              salida: .pfx/.p12 en memoria
    ├── td-net/                 salida: descargas, TSA, OCSP/CRL/AIA, TSL
    └── td-os/                  salida: archivos, abrir con el SO, LibreOffice/Word, sesión de Windows, aleatoriedad
services/
└── tramitedoc-agent/   binario de escritorio
```

El servidor `tramitedoc-api` depende de estos crates por git, fijado a un commit: cambiar la API
pública del motor (`td-application`, `td-pades`, `td-grpc::convert`…) obliga a actualizarlo allá.

Reglas: el núcleo (`td-domain`, `td-application`, `td-pades`, `td-stamp`, `td-x509`) no hace
E/S y solo depende hacia adentro; un adaptador nunca depende de otro; los binarios son la raíz de
composición. La CI lo verifica (job _Arquitectura hexagonal_).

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

- El agente escucha **solo en loopback** y atiende páginas de cualquier dominio (un único
  instalador para todas las entidades); `allowed_origins` puede restringirlas (`https://*.dominio`). Antes de que una página web firme, pide confirmación en un diálogo del
  sistema (`confirm_signing`) y registra cada intento en `signatures.jsonl`. gRPC local exige un
  token de sesión que solo el usuario puede leer.
- `read_file`, `open_folder` y demás operaciones de archivos quedan dentro de `documents_path`.

## Pruebas

El material de prueba está en [`test/`](test/README.md) (PDF, PKI de prueba y referencia de
firmas). Todo se corre con `make`:

| Comando | Qué hace |
| --- | --- |
| `make test` | Todas las pruebas del workspace, como la CI |
| `make test PKG=td-dnie` | Las de un crate |
| `make test T=origin` | Solo las que contienen `origin` en el nombre |
| `make test-dnie` | DNIe con tarjetas simuladas (v1, v2 y 3.0) |
| `make test-keychain` | macOS: Keychain temporal con la PKI de prueba |
| `make test-perf` | Tiempos de firma (compilación release) |
| `make test-sign` | Reporte de firma con la PKI de prueba; `UPDATE=1` reescribe la referencia |
| `make test-real` | Reporte con certificados reales (`TD_REAL_PFX_PASSWORD`) |
| `make check` | Formato, clippy y pruebas, como la CI |

- **Contrato WebSocket**: `contracts/ws/cases/*.json` (65 casos capturados de la 1.x); las
  diferencias intencionales están en su README. El contrato REST vive en `tramitedoc-api`.
- **Referencia de firmas**: `test/test/out/` (los 17 casos firmados con la PKI de prueba de
  `test/test/pki/`); el validador la comprueba en la CI.
- **Almacenes reales** en la CI: Keychain temporal (macOS) y almacén MY con la PKI de prueba
  (Windows).
- **Reporte de firma** (a pedido, nunca en la CI): `make test-sign` firma los 17 casos con la PKI de
  prueba y los compara con `test/test/out/` (resultado en `target/test-sign/`);
  `make test-sign UPDATE=1` actualiza la referencia.
- **Certificados reales** (a pedido, nunca en la CI): `TD_REAL_PFX_PASSWORD=… make test-real` firma todos
  los casos con los `.pfx` de `test/real/certs/` y deja los PDF, el esperado al lado y un
  `REPORT.md` en `test/real/out/` (todo ignorado por git). Ver
  [`test/real/README.md`](test/real/README.md).

## Publicación

Tags `v2.*` → `release-rust.yml`: binarios para Windows, macOS y Linux e instalador de Windows,
publicados en R2 (`v<versión>/…`, `beta.json`, `latest.json`). La imagen del servidor la publica
`tramitedoc-api`. Los
nombres de los archivos en R2 son los que esperan `scripts/install.sh` y
`tramitedoc-gui/scripts/fetch-agent.ps1`: no cambiarlos sin actualizar esos scripts. Detalle en
[`docs/release.md`](docs/release.md).

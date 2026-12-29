# Publicación y salida a producción

Este repositorio publica la **2.x**. Las **1.x** se publican desde
`tramitedoc-agent-py`, en el mismo bucket de R2 y con los mismos nombres de
archivo, así que `scripts/install.sh` y `tramitedoc-gui/scripts/fetch-agent.ps1`
funcionan con las dos.

| Workflow           | Cuándo               | Qué hace                                                                                                                                                                            |
| ------------------ | -------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `release-rust.yml` | tag `v2.*` (o mayor) | Agente para Windows, macOS (arm64 y x86_64) y Linux (amd64 y arm64), instalador de Windows (la imagen del servidor la publica `tramitedoc-api`). En PRs que tocan el empaquetado solo compila. |
| `promote.yml`      | manual               | Apunta `latest.json` o `beta.json` a una versión ya publicada (promoción o rollback).                                                                                               |
| `retry-runner.yml` | automático           | Relanza los trabajos que GitHub canceló por no tener una máquina libre (pasa con macOS arm64). Un fallo real no se reintenta. |

## Canales

- **`beta.json`**: lo actualiza cualquier tag. Un tag con sufijo de
  pre-release (`v2.0.0-beta.1`) **solo** toca `beta.json`.
- **`latest.json`**: lo que instalan todos. Lo actualiza un tag estable
  (`v2.0.0`), o `promote.yml`.

Cada versión queda en `v<versión>/` con los binarios, `SHA256SUMS` y
`manifest.json` (el contenido que tendrá el canal).

Además, cada tag crea la **release de GitHub** «Tramitedoc Agent <versión>»
(`scripts/release/github.sh`), como en stella-sign: la sección de la versión en
`docs/CHANGELOG.md` como notas y los archivos con la versión en el nombre
(`tramitedoc-agent-<versión>-macos-arm64`, `…-windows-x64-setup.exe`, …) más
`SHA256SUMS.txt`. Las `-alpha`/`-beta`/`-rc` son pre-releases, así que GitHub no
las muestra en la portada del repositorio hasta la primera versión estable.
Para rehacer la release de un tag ya publicado:
`scripts/release/github.sh <versión> <carpeta con los archivos de R2>`.

Instalar la beta:

- **Windows**: el instalador de `beta.json` → `downloads.windows`.
- **macOS / Linux**: `curl -fsSL <R2>/install.sh | TRAMITEDOC_CHANNEL=beta sh`.
- **tramitedoc-gui**: `$env:AGENT_VERSION="2.0.0-beta.2"` antes de `fetch-agent.ps1`.

## Publicar

1. Cambiar `version` en `[workspace.package]` de `Cargo.toml` (el tag tiene
   que coincidir: el workflow falla si no).
2. `make tag` (crea y publica `v<versión>`).
3. Revisar el release de GitHub (marcado como pre-release si corresponde) y el canal.

## Promover y volver atrás

`Actions → Promover versión → Run workflow`:

- **Promover la beta a todos**: `version=2.0.0-beta.3`, `channel=latest`.
- **Volver a la 1.x**: `version=1.1.8`, `channel=latest`. Los equipos que ya
  tienen la 2.x siguen con ella hasta reinstalar: el instalador de la 1.x se
  instala encima (mismo `AppId`).

El workflow comprueba que todos los archivos de esa versión existan antes de
tocar el canal.

## Actualización automática

Los instaladores programan `tramitedoc-agent update`, que lee `<update_url>/<canal>.json`
(por defecto `https://sign.stella.org.pe/latest.json`) e instala la versión publicada **solo si es
más nueva** que la instalada (nunca baja de versión: un rollback de `latest.json` solo afecta a las
instalaciones nuevas; los equipos ya actualizados se reinstalan a mano).

| Sistema | Quién lo ejecuta                                                                | Qué hace                                                                                                                                         |
| ------- | ------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| Windows | Tarea `TramitedocAgentUpdate` como **SYSTEM**, 15 min tras arrancar y cada 6 h  | Descarga el instalador a `C:\Tramitedoc\updates`, lo instala en silencio (`/VERYSILENT`, conserva tareas y política) y vuelve a abrir el agente en la sesión activa |
| macOS   | LaunchDaemon `pe.tramitedoc.update` (root), al cargar y cada 6 h                 | Reemplaza `/usr/local/bin/tramitedoc-agent`; el agente detecta el cambio, se cierra y launchd lo vuelve a abrir                                   |
| Linux   | `tramitedoc-update.timer` (root), 15 min tras arrancar y cada ~6 h               | Igual que macOS, con systemd (`Restart=always`)                                                                                                  |

Comprobaciones antes de instalar:

1. El archivo coincide con su SHA-256 en `v<versión>/SHA256SUMS` (que el workflow ya publica).
2. **Windows:** el instalador tiene una firma Authenticode válida **del mismo publicador** que el
   `tramitedoc-agent.exe` instalado. **macOS:** el binario está firmado por el mismo *Team ID*.
3. Si el agente instalado **no está firmado** (betas), no se actualiza salvo que la política tenga
   `allow_unsigned_updates: true` (instalador: `/ALLOW_UNSIGNED=1`). Solo se lee de `policy.json`.

Como la tarea de Windows corre como SYSTEM, el instalador deja `C:\Tramitedoc` escribible solo por
Administradores y SYSTEM (los usuarios leen y ejecutan): por herencia de `C:\`, antes cualquier
usuario podía modificarlo.

Probar a mano: `tramitedoc-agent update --check` (sale con `10` si hay una versión nueva) o
`tramitedoc-agent update` como administrador/root. Logs: `C:\Tramitedoc\logs\update.log`
(e `update-install.log` del instalador), `/Library/Logs/tramitedoc-update.log`,
`/var/log/tramitedoc-update.log`. Desactivar en un equipo: `AUTOUPDATE=0` al instalar.

## Firma de código

Los pasos de firma corren solo si los secretos existen. En **pre-release** son
opcionales (se publica sin firmar, con aviso). En una versión **estable** son
obligatorios: el workflow falla sin ellos.

| Plataforma                                                                       | Secretos                                                                                                                      | Qué se firma                                                                                                                                                 |
| -------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Windows (eSigner de SSL.com, el certificado EV de `installers/windows/sign.ps1`) | `ES_USERNAME`, `ES_PASSWORD`, `ES_CREDENTIAL_ID`, `ES_TOTP_SECRET`                                                            | `tramitedoc-agent.exe` (antes de empaquetarlo) y el instalador. Se verifica con `Get-AuthenticodeSignature`.                                                 |
| macOS (Developer ID)                                                             | `APPLE_CERT_P12` (base64), `APPLE_CERT_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_TEAM_ID`, `APPLE_APP_PASSWORD` | Binario con hardened runtime, notarizado con `notarytool`. Un ejecutable suelto no se puede engrapar: Gatekeeper consulta el ticket en línea la primera vez. |

R2 usa los secretos y variables del entorno `cloudflare` (`R2_ACCESS_KEY_ID`,
`R2_SECRET_ACCESS_KEY`, `R2_BUCKET_NAME`, `R2_ENDPOINT_URL`, `R2_PUBLIC_URL`).

## Qué cambia al instalar la 2.x encima de la 1.x

- Mismas rutas (`C:\Tramitedoc`, `%LOCALAPPDATA%\Tramitedoc\config.json`, logs),
  misma tarea programada y el mismo mutex de instancia única. El `config.json`
  existente se respeta.
- El WebSocket escucha **solo en `127.0.0.1`** (la 1.x escuchaba en todas las
  interfaces). El instalador quita la regla de firewall que ya no hace falta.
- Ya no se excluye `C:\Tramitedoc` del antivirus (la 1.x lo hacía por su
  empaquetado de un solo archivo). Se mantiene el permiso de "Acceso controlado
  a carpetas" para el agente, ONLYOFFICE y Word.
- Páginas de cualquier dominio, como en la 1.x: el mismo instalador sirve a
  todas las entidades. Desde la 2.0.0 no hay lista de dominios (`ORIGINS` y
  `allowed_origins` ya no existen; una política anterior que lo traiga se ignora).

## Beta: qué probar antes de promover

En equipos reales del grupo piloto, con la 1.x como referencia:

- [ ] **Instalar encima de la 1.x** y comprobar que arranca sola al iniciar
      sesión, al desbloquear y con cambio rápido de usuario (dos usuarios).
- [ ] Firmar desde el **SGD web** (WebSocket) con certificado del almacén de
      Windows, con **DNIe** (v2 y v3) y con `.pfx`.
- [ ] **DNIe 3.0 en macOS y Linux** (lector PC/SC): aparece en `list_certificates` y firma.
- [ ] Visto bueno, membrete y numerador: el sello coincide con el de la 1.x.
- [ ] Las firmas validan en **Adobe Acrobat** y **FirmaPerú**.
- [ ] Con TSA acreditada: PAdES-B-T y, con revocación disponible, B-LT.
- [ ] `validate_document` da lo mismo que la 1.x en documentos reales, salvo
      los alterados (que la 1.x daba por válidos).
- [ ] Guardar en `Documentos\TDOCUMENTOS` con "Acceso controlado a carpetas"
      activado.
- [ ] Desinstalar, y **rollback**: instalar la 1.x encima de la 2.x.
- [ ] macOS: Keychain y DNIe por PC/SC; el binario firmado pasa Gatekeeper.

El servidor (`tramitedoc-api`) se publica y prueba desde su propio repositorio.

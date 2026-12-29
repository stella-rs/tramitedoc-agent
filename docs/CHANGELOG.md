# Changelog

Versiones 2.x (este repositorio). El historial de las 1.x está en `tramitedoc-agent-py`.

## 2.0.0-beta.7 - 2026-12-29

### Seguridad

- **Permiso por página web:** la primera vez que una página usa el agente, el usuario decide en un diálogo del
  sistema si la permite. Hasta entonces la página solo sabe que hay un agente: no ve certificados, datos del
  equipo ni documentos. El permiso se recuerda en `sites.txt`; si se rechaza, no se vuelve a preguntar en
  5 minutos. Las apps locales no lo necesitan y cada firma se sigue confirmando aparte. Se controla con
  `confirm_sites` (activo por defecto).
- Los diálogos muestran completa la dirección de la página.

## 2.0.0-beta.6 - 2026-12-29

El agente funciona igual que en la beta.5; cambia cómo se compila y se prueba.

### Cambiado

- El binario para Mac Intel se compila en una máquina Intel y se ejecuta antes de publicarse.
- Las pruebas de macOS corren en Intel, y los trabajos que GitHub cancela por falta de máquina se
  relanzan solos.

## 2.0.0-beta.5 - 2026-12-29

Reemplaza a la beta.4, que no llegó a publicarse: incluye también sus cambios.

### Seguridad

- **Una página web ya no puede hacer que el agente abra un programa:** `open_base64_doc`,
  `download_and_open` y `download_to_temp` solo aceptan documentos (PDF, Word, Excel, PowerPoint,
  OpenDocument, RTF, TXT, CSV, PNG y JPG). Antes aceptaban cualquier tipo, también `.exe` o `.bat`.
- **`local_path` y `logo_path` de una página web** solo pueden apuntar a la carpeta de documentos
  del agente. Las apps locales siguen usando todo el disco.
- Un PDF con un `ByteRange` malicioso se informa como firma no válida; antes interrumpía la validación.
- El diálogo de confirmación muestra el nombre del archivo en una sola línea y recortado: ya no
  puede alterar el resto del mensaje.
- Límites para logos (25 megapíxeles) y descargas (200 MB), que antes podían agotar la memoria.

### Cambiado

- Nuevo logo de Stella en el instalador de Windows y la documentación.
- **Firma de muchas páginas:** el PDF se lee una sola vez y no una por página. En un escaneado de 40
  páginas y 20 MB, firmar todas baja de 5 s a 0,07 s. Los bytes del resultado son los mismos.
- La validación calcula una sola vez la parte común a todas las firmas del documento.
- `make test-perf` tiene un tiempo máximo por caso y corre en la CI.
- El material de `test/test/` pasa a `test/`, y se retira la colección Bruno (`docs/bruno`).

## 2.0.0-beta.4 - 2026-12-29

### Agregado

- **Rótulo «Firma Digital» junto al logo** (`logo_label`, en `sign_document`, en las sesiones de firma y en gRPC): el
  sello `firma` dibuja una barra y «Firma Digital» a la derecha del logo, como texto. Sin la opción el sello no cambia.

## 2.0.0-beta.3 - 2026-12-22

### Agregado

- **Sesiones de firma, protocolo 2** (`sign_session`): el agente declara
  `X-Tramitedoc-Session-Protocol: 2` y firma las sesiones con **membrete** (`kind: "membrete"`,
  una firma en la página 1) y con **varias posiciones** (`placements`: cada una sobre el resultado
  de la anterior, un solo PDF y una sola aprobación). Requiere tramitedoc-api con sesiones de
  protocolo 2.

### Cambiado

- **Marca Stella:** el editor del instalador de Windows, `CompanyName` y `LegalCopyright` del
  `.exe`, el certificado de firma de código por defecto (`sign.ps1` y `generate-cert.ps1`) y la
  documentación pasan de «Gobierno Regional de Ayacucho - OTIC» a «Stella». Los ejemplos usan
  `Lima, Peru`; las grabaciones de la 1.x (`contracts/`) y las salidas esperadas del sello no cambian.
- Documentación: `lugar` no tiene valor por defecto (es `""`); decía `"Ayacucho, Peru"`.
- **Cualquier dominio, siempre:** el agente atiende páginas web de cualquier dominio sin
  configurar nada por entidad. `allowed_origins` deja de existir: si un `config.json` o una política del
  equipo anterior lo trae (por ejemplo de una instalación con `ORIGINS`), se ignora (la política lo
  avisa en el registro), en lugar de rechazar con 403 a los SGD que no estaban en la lista. Los
  instaladores ya no aceptan `ORIGINS` (`/ORIGINS=` en Windows). La firma sigue pidiendo
  confirmación al usuario (`confirm_signing`), y si la política no se puede leer el agente solo
  atiende apps locales.
- **Scripts de instalación más claros** (`install.sh` / `uninstall.sh`), como los de stella-sign:
  colores (salvo `NO_COLOR` o salida redirigida), pasos `==>`, barra de progreso con porcentaje y
  MB, contraseña pedida con `Password for <usuario>:` y, al terminar, el comando para desinstalar
  (o para volver a instalar). Mensajes en inglés.
- `install.sh` verifica el SHA-256 del binario contra el `SHA256SUMS` de la versión y comprueba
  que el agente responda en el puerto 8765.
- `uninstall.sh` dice si el agente no estaba instalado y dónde quedan la configuración, el registro
  de firmas y los documentos.
- La CI instala y desinstala con los scripts en macOS y Linux en cada PR que los toca.
- `install.sh` y `uninstall.sh` son `sh` POSIX, como los de stella-sign: se instala con
  `curl -fsSL https://sign.stella.org.pe/install.sh | sh` (con `| bash` también funciona).
- Releases de GitHub como las de stella-sign: título «Tramitedoc Agent <versión>», notas del
  CHANGELOG y archivos con la versión en el nombre, más `SHA256SUMS.txt`.

### Corregido

- El instalador de Windows esperaba siempre 30 s y registraba que el agente no respondía: lo
  comprobaba con una petición HTTP que el agente (solo WebSocket) cierra sin contestar. Ahora
  comprueba la conexión TCP al puerto 8765.
- `AUTOUPDATE=0` en `install.sh` no desactivaba las actualizaciones: ahora se escribe en la
  política del equipo (`auto_update`).
- En Linux, `install.sh` instala `libpcsclite` si falta: sin ella el agente no arrancaba.
- «Promover versión» genera el `SHA256SUMS` de las versiones 1.x, que no lo tenían, para que
  `install.sh` pueda instalarlas en un rollback.

## 2.0.0-beta.2 - 2026-12-05

Un único instalador para todas las entidades, DNIe 3.0 en macOS y Linux y firma más rápida.

### Nuevo

- **DNIe 3.0 en macOS y Linux**: el agente lista su certificado de firma y firma con él por
  PC/SC, con los comandos del manual de APDUs de RENIEC (applet IAS, PIN de 12 bytes, llave
  `0x82`, RSA PKCS#1 v1.5 con SHA-256). Antes se detectaba y se ocultaba. Si una tarjeta exige
  canal seguro (PACE con el CAN), al firmar se responde un mensaje que indica usar Windows.
  Portado de stella-sign 0.4.0.
- `allowed_origins` acepta subdominios con comodín: `https://*.unsch.edu.pe` (no el dominio raíz,
  otro esquema ni otro puerto).
- WebSocket: `sign_document` y `sign_membrete_document` aceptan `logo_base64` (PNG en base64,
  con o sin prefijo `data:image/png;base64,`, hasta 512 KB). Tiene prioridad sobre `logo_url` y
  `logo_path`; si es inválido o supera el límite, la respuesta es un error `invalid_params`.

### Cambiado

- **El agente atiende páginas de cualquier dominio** sin configurarlo: un único instalador sirve
  a todas las entidades. `allowed_origins` vacío (o `"*"`) = cualquier dominio; en la
  2.0.0-beta.1 la lista vacía solo aceptaba apps locales. La firma desde una página web sigue
  pidiendo confirmación (`confirm_signing`).
- **Firma más rápida** (portado de stella-sign 0.5.0; medido con `cargo test --release -p
  tramitedoc-agent --test perf -- --ignored --nocapture`): firmar las 3 páginas de un A4 pasa de
  ~14 a ~10 ms, una firma más sobre un PDF con 12 revisiones de ~23 a ~9 ms y 20 documentos de
  3 páginas de ~262 a ~200 ms.
  - Leer un PDF ya no es cuadrático en el número de revisiones: la comprobación de la tabla xref
    solo decodifica la tabla y su trailer (antes, hasta 1 MB por cada revisión, y cada página
    firmada agrega una).
  - El logo se decodifica, reescala y comprime una sola vez y se reutiliza entre páginas,
    documentos y solicitudes.
  - El logo se incrusta una sola vez por documento (`/TdImageId`): firmar varias páginas, o
    varios firmantes con el mismo logo, ya no repite la imagen y el archivo pesa menos.
- **LTV con menos consultas de red**: las firmas de un mismo documento reutilizan la revocación
  obtenida para la primera, y los certificados de emisor (AIA) y las CRL descargados se
  reutilizan durante 10 minutos. El OCSP se pide siempre de nuevo, para que sea posterior a cada
  firma.

### Corregido

- **Instalador de Windows**: con «Iniciar con Windows», al terminar inicia el agente en las
  sesiones abiertas (por la tarea programada, nunca como administrador) y espera hasta 30 s a que
  responda, así el SGD lo detecta en cuanto el usuario vuelve, también en instalaciones
  silenciosas (`/VERYSILENT`). Antes solo se iniciaba con la casilla del final del asistente.
  Portado de stella-sign 0.5.0.

## 2.0.0-beta.1

Reescritura completa en Rust, compatible con los clientes actuales: mismo protocolo WebSocket,
misma API REST, misma base de datos y mismos nombres de archivo en R2.

### Repositorio

- El servidor (`tramitedoc-api`: REST, gRPC de servidor, PostgreSQL, Zitadel) pasa a su propio
  repositorio, que usa el motor de firma de este por git. Aquí quedan el agente y el motor.

### Nuevo

- **gRPC** (`proto/tramitedoc/v1`): local en el agente (`127.0.0.1:8766`, token de sesión) y en
  el servidor, en el mismo puerto que REST. El documento, el `.pfx` y el logo pueden ir en bytes.
- **PAdES-B-LT**: con TSA, la firma incrusta cadenas y revocación (`/DSS`) si están completas.
- **Validación completa**: integridad, firma, cobertura, cadena hasta las CAs de la TSL de
  INDECOPI (más `trust_anchors`), revocación (DSS y OCSP/CRL en línea) y sello de tiempo.
- Agente: `allowed_origins`, `grpc_port`, `trust_anchors`, `ltv` y `validation_online` en
  `config.json`.
- Servidor: imagen Docker, migraciones automáticas, `create-key --check-domains/--expires-at`.
- Publicación con canales `beta` y `latest`, promoción y rollback (`promote.yml`), y
  `SHA256SUMS` por versión.

### Corregido respecto a la 1.x

- `validate_document` daba por válido un PDF modificado después de firmarse.
- `trust_chain_verified` era `true` aunque no hubiera cadena de confianza.
- Con TSA, firmar con una cadena que no se podía validar fallaba por completo; ahora sale B-T.
- El WebSocket escuchaba en todas las interfaces; ahora solo en loopback.
- Servidor: sin `ZITADEL_PROJECT_ID`, cualquier usuario de la organización era administrador;
  ahora la administración queda cerrada hasta configurarlo.
- Servidor: crear una key ignoraba `check_domains` y `expires_at`.
- Servidor: `logo_path` leía archivos del disco del servidor a pedido del cliente.
- Servidor: `LOGO_URL` y `TSA_URL` no se aplicaban en la API REST.

### Instalación

- El instalador de Windows ya no crea la regla de firewall ni excluye `C:\Tramitedoc` del
  antivirus, y quita las que dejó la 1.x. Se instala encima de la 1.x (mismo `AppId`).
- Ejecutable nativo, sin intérprete empaquetado.

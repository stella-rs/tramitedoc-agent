# test

Material de prueba. **Nada de esto tiene valor legal.**

La PKI de prueba y `stamp/expected.json` se generaron una sola vez con la 1.x (repositorio
`tramitedoc-agent-py`); los scripts quedan en el historial de git
(`git show 85e529a:scripts/fase0/<script>`). La referencia de firmas (`test/out/`) la genera la 2.x
con `make test-sign UPDATE=1`.

## Estructura

```
pdf/          PDFs a firmar (los mismos para la PKI de prueba y los certificados reales)
pki/          certificados de prueba (fir, fau, ltv…)
out/          referencia: los 17 casos firmados con la PKI de prueba, y manifest.json
stamp/        valores de la 1.x para los sellos
real/         certificados reales: ignorado, salvo README.md y certs/.gitkeep
  certs/      los .pfx de cada colaborador
  out/        resultado de `make test-real`
```

## Qué comprueba cada prueba

| Orden              | Qué garantiza                                                                    | CI  |
| ------------------ | -------------------------------------------------------------------------------- | --- |
| `make test`        | Todo lo que no necesita hardware ni red: contratos, sellos, firma y validación.  | sí  |
| `make test-perf`   | Que firmar y validar no se vuelva lento: cada caso tiene un tiempo máximo.       | sí  |
| `make test-sign`   | Los 17 casos contra la referencia, con un reporte para mirarlos.                 | no  |
| `make test-real`   | Los mismos casos con certificados reales, TSL y OCSP/CRL en línea.               | no  |
| `make test-keychain` | Firma con el Keychain de macOS.                                                | sí  |

`crates/td-pades/tests/session.rs` asegura que firmar varias páginas de una vez da **los mismos
bytes** que firmarlas una por una.

Los 17 casos de `test/out/manifest.json` (firma, visto bueno, numerador y membrete):

- `make test-sign`: los firma con la PKI de prueba, sin red, y los compara con `test/out/`. El
  resultado queda en `target/test-sign/` (cada PDF, su `.esperado.pdf` y `REPORT.md`).
- `make test-sign UPDATE=1`: reescribe la referencia `test/out/` (después, revisar y commitear).
- `make test-real`: igual con los `.pfx` de `real/certs/`, contra la TSL de INDECOPI; resultado en
  `real/out/`.

## `test/pki/`: PKI de prueba

Las claves privadas están en el repositorio **a propósito**: ningún sistema real
debe confiar en `root-ca.pem`.

- `root-ca.pem`: CA raíz "Tramitedoc TEST Root CA - NO CONFIAR".
- `fir.pem`: persona natural, estilo FIR (DNI `12345678` en el CN y en `serialNumber`).
- `fau.pem`: firma de entidad, estilo FAU (RUC en el CN, DNI `87654321` en `serialNumber`).
- `apple-dev.pem`: firma de código emitida por "Apple Inc. TEST" (el Keychain lo descarta).
- `noku.pem`: sin Key Usage; solo se acepta por la convención de nombre `FAU`.
- `expired.pem`: vencido en 2021, con DNI en `serialNumber` como `DNI:11223344`.
- `ec256.pem`: clave EC P-256.

PKCS#12 con la contraseña `prueba123` (extensión `.p12`, porque `.gitignore`
excluye `*.pfx`):

- `fir.p12` y `ec256.p12`: PBES2/AES.
- `fir-legacy.p12` y `ec256-legacy.p12`: PBES1/3DES. Son los que aceptan `security import` en
  macOS e `Import-PfxCertificate` en el CI de Windows.

`expected.json`: lo que respondía la 1.x para cada certificado (modelos de
DNIe, Windows y Keychain, filtros y `certificate_details`). Lo comprueba
`crates/td-x509/tests/python_parity.rs`.

### `test/pki/ltv/`: revocación

CA intermedia (`ica`, emitida por `root-ca`) con AIA, OCSP y CRL bajo
`http://pki.td.test/`, un certificado vigente (`good`, DNI `22334455`) y uno
revocado el 2026-01-15 (`revoked`, DNI `33445566`), con sus respuestas OCSP y
CRL. Lo usa `crates/td-pades/tests/ltv.rs` con un servidor en memoria.

## `stamp/expected.json`

Cajas y textos de los sellos calculados por la 1.x. Lo comprueba
`crates/td-stamp/tests/python_parity.rs`.

## `pdf/`: PDFs de entrada

PDFs sintéticos escritos a mano (xref clásica, contenido sin comprimir): `a4-1p`, `a4-3p`,
`letter-1p`, `a4-rotated` (`/Rotate 90`), `a4-form` (AcroForm), `a4-utf8` (tildes y ñ) y
`broken-xref` (offsets desplazados 7 bytes).

Además, las **plantillas reales del SGD** (`sgd-*.pdf`: carta, informe, informe técnico,
memorándum, memorándum múltiple, oficio, oficio múltiple, proveído y solicitud), exportadas a PDF
desde los `.docx` del SGD con el conversor de ONLYOFFICE (`x2t`). Son A4, de 1 página salvo
los «múltiple» (2), y conservan el membrete, el escudo de fondo (marca de agua al 25 % de opacidad
como máximo) y los campos `${...}` sin llenar:
sirven para ver dónde cae el sello sobre un documento real. No forman parte de la referencia de
`test/out/`. La consola las ofrece en Sistemas → Pruebas y como PDF de muestra en Perfiles.

Para revisar los resultados a simple vista, cada página trae:

- **Cuadrícula** cada 50 pt, con etiquetas cada 100 pt en coordenadas del PDF (las mismas de `/Rect`)
  y un marco en el borde de la página.
- **Zonas esperadas** en líneas punteadas, con el `/Rect` de la referencia: firma por defecto, firma
  con `stamp_x=0.1 stamp_y=0.5`, V°B° 1, 2 y 3, membrete y numerador. Si un sello sale de su
  recuadro, se ve.
- Texto en **Agency FB** (regular y negrita) incrustada en el PDF; su licencia permite incrustarla
  (`fsType` 0x0008), pero los `.ttf` no se suben al repositorio.

Los sellos no dependen del contenido de la página (solo de su tamaño y rotación). `a4-1p`
conserva el texto literal `Pagina 1`, que la prueba de documento alterado modifica.

## `test/out/`: referencia de firmas

Los 17 casos firmados por la 2.x con la PKI de prueba sobre los PDF de `pdf/`; `manifest.json`
indica qué caso produjo cada archivo. El validador los valida en la CI
(`crates/td-pades/tests/validate_reference.rs`), `td-stamp` calcula sobre ellos los sellos de V°B°
apilados, y los reportes comparan contra ellos la estructura: campos `FirmaDigitalN`,
`VistoDigitalN`, `NumeracionDigitalN`, marcas de V°B° y `/Rect`. No se comparan byte a byte,
porque la fecha de firma cambia en cada ejecución.

Las posiciones de los sellos coinciden con las de la 1.x: `stamp/expected.json` (240 cajas de la
1.x) y los contratos de `contracts/ws/` lo verifican. Los PDF firmados por la 1.x ya no están en el
repositorio; quedan en el historial de git (`git show e2dc3e5:testdata/test/golden/<archivo>`).

## Pendiente: casos que no se pueden generar en CI

Requieren hardware o documentos reales, y nunca se suben al repositorio.

- **Hecho:** firma y visto bueno con un `.pfx` real sobre todos los PDF de `pdf/`, contra la
  TSL de INDECOPI y OCSP/CRL en línea: `make test-real` (ver [`real/README.md`](real/README.md)).
- DNIe v1/v2 y v3 (con CAN) en Windows y macOS.
- Certificados del almacén de Windows (CNG/CAPI) y del Keychain de macOS.
- PAdES-B-T con la TSA real (RENIEC u ONPE) y un certificado de cadena válida.
- PDFs reales del SGD: PDF/A, xref streams y object streams, PDFs cifrados, PDFs ya firmados por
  el firmador legacy (`VistoBueno*`).

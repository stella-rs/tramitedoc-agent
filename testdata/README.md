# testdata

Material de prueba. **Nada de esto tiene valor legal.**

Todo está congelado: se generó una sola vez, con la versión 1.x del agente
(repositorio `tramitedoc-agent-py`) como referencia, y desde entonces solo se
lee. Los scripts que lo generaron ya no están en este repositorio; quedan en el
historial de git (`git show 85e529a:scripts/fase0/<script>`) por si alguna vez
hace falta regenerarlo.

## Estructura

```
pdf/   PDFs a firmar (los mismos para la PKI de prueba y los certificados reales)
stamp/        valores de la 1.x para los sellos
test/         PKI de prueba: se sube al repositorio
  pki/        certificados de prueba (fir, fau, ltv…)
  golden/     PDFs esperados, firmados por la 1.x, y manifest.json
  out/        resultado de `make test-sign` (ignorado)
real/         certificados reales: ignorado, salvo README.md y certs/.gitkeep
  certs/      los .pfx de cada colaborador
  out/        resultado de `make test-real`
```

`make test-sign` y `make test-real` firman los mismos 17 casos de `test/golden/manifest.json`
(firma, visto bueno, numerador y membrete) y dejan en `out/` cada PDF junto a su
`.esperado.pdf` y un `REPORT.md` con la comparación y la validación.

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

Para revisar los resultados a simple vista, cada página trae:

- **Cuadrícula** cada 50 pt, con etiquetas cada 100 pt en coordenadas del PDF (las mismas de `/Rect`)
  y un marco en el borde de la página.
- **Zonas esperadas** en líneas punteadas, con el `/Rect` de `test/golden/`: firma por defecto, firma
  con `stamp_x=0.1 stamp_y=0.5`, V°B° 1, 2 y 3, membrete y numerador. Si un sello sale de su
  recuadro, se ve.
- Texto en **Agency FB** (regular y negrita) incrustada en el PDF; su licencia permite incrustarla
  (`fsType` 0x0008), pero los `.ttf` no se suben al repositorio.

Los sellos no dependen del contenido de la página (solo de su tamaño y rotación), así que estos PDF
dan las mismas posiciones que los que usó la 1.x para `test/golden/`; los `.esperado.pdf` de los
reportes muestran todavía la versión anterior, sin guías. `a4-1p` conserva el texto literal
`Pagina 1`, que la prueba de documento alterado modifica.

## `test/golden/`: PDFs firmados por la 1.x

Firmados por la 1.x junto con los fixtures de `contracts/ws/`. `manifest.json`
indica qué caso produjo cada archivo. El validador Rust los valida
(`crates/td-pades/tests/validate_golden.rs`) y sirven para comparar estructura
(campos `FirmaDigitalN`, `VistoDigitalN`, `NumeracionDigitalN`, `/Rect`,
revisiones, atributos CMS) y sellos con lo que firma la 2.x. No se comparan
byte a byte: la fecha de firma cambia en cada ejecución.

## Pendiente: casos que no se pueden generar en CI

Requieren hardware o documentos reales, y nunca se suben al repositorio.

- **Hecho:** firma y visto bueno con un `.pfx` real sobre todos los PDF de `pdf/`, contra la
  TSL de INDECOPI y OCSP/CRL en línea: `make test-real` (ver [`real/README.md`](real/README.md)).
- DNIe v1/v2 y v3 (con CAN) en Windows y macOS.
- Certificados del almacén de Windows (CNG/CAPI) y del Keychain de macOS.
- PAdES-B-T con la TSA real (RENIEC u ONPE) y un certificado de cadena válida.
- PDFs reales del SGD: PDF/A, xref streams y object streams, PDFs cifrados, PDFs ya firmados por
  el firmador legacy (`VistoBueno*`).

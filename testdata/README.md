# testdata

Material de prueba de la migración a Rust (fase 0). **Nada de esto tiene valor legal.**

## `pki/`: PKI de prueba

Lo genera `scripts/fase0/make_pki.py`. Las claves privadas están en el repositorio **a propósito**:
ningún sistema real debe confiar en `root-ca.pem`.

- `root-ca.pem`: CA raíz "Tramitedoc TEST Root CA - NO CONFIAR".
- `fir.pem`: persona natural, estilo FIR (DNI `12345678` en el CN y en `serialNumber`).
- `fau.pem`: firma de entidad, estilo FAU (RUC en el CN, DNI `87654321` en `serialNumber`).
- `apple-dev.pem`: firma de código emitida por "Apple Inc. TEST" (el Keychain lo descarta).
- `noku.pem`: sin Key Usage; solo se acepta por la convención de nombre `FAU`.
- `expired.pem`: vencido en 2021, con DNI en `serialNumber` como `DNI:11223344`.
- `ec256.pem`: clave EC P-256.

`scripts/fase0/make_p12.py` empaqueta los certificados en PKCS#12 con la contraseña `prueba123`.
La extensión es `.p12`, porque `.gitignore` excluye `*.pfx`:

- `fir.p12` y `ec256.p12`: PBES2/AES.
- `fir-legacy.p12` y `ec256-legacy.p12`: PBES1/3DES. Son los que aceptan `security import` en
  macOS e `Import-PfxCertificate` en el CI de Windows.

`expected.json`: valores que produce el **código real del agente Python** para cada certificado:
modelos de DNIe, Windows y Keychain, filtros y `certificate_details`. Lo genera
`scripts/fase0/x509_expected.py` y lo comprueba `crates/td-x509/tests/python_parity.rs`.

Además, `capture_ws.py` genera `.pfx` temporales de `fir` y `fau` para los casos con `pfx_url`;
esos no se guardan.

## `pdf/source/`: PDFs de entrada

Los genera `scripts/fase0/make_source_pdfs.py`. Son PDFs sintéticos escritos a mano: A4 de 1 y 3
páginas, carta, página rotada 90°, AcroForm, texto con tildes y ñ, y xref rota.

## `golden/`: PDFs firmados por la versión Python

Los genera `scripts/fase0/capture_ws.py` junto con los fixtures de `contracts/ws/`. `manifest.json`
indica qué caso produjo cada archivo.

Los PDFs no se comparan byte a byte, porque la fecha de firma cambia en cada ejecución. Sirven
para:

- validar en Adobe Reader, FirmaPerú y pyHanko lo que produzca el motor Rust y compararlo con estos;
- comparar estructura: campos (`FirmaDigitalN`, `VistoDigitalN`, `NumeracionDigitalN`), `/Rect`,
  número de revisiones y atributos CMS;
- comparar visualmente los sellos.

## Pendiente: casos que no se pueden generar en CI

Requieren hardware o documentos reales. Se agregan a mano en `golden/real/`, con autorización y
sin datos personales:

- DNIe v1/v2 y v3 (con CAN) en Windows y macOS.
- Certificados del almacén de Windows (CNG/CAPI) y del Keychain de macOS.
- PAdES-B-T con la TSA real (RENIEC u ONPE) y un certificado de cadena válida.
- PDFs reales del SGD: PDF/A, xref streams y object streams, PDFs cifrados, PDFs ya firmados por
  el firmador legacy (`VistoBueno*`).

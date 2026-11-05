# Prueba con certificados reales

Todo lo que hay en esta carpeta, salvo este README, está en `.gitignore`: los certificados y los
PDF firmados **nunca se suben** (cada `.pfx` tiene la clave privada de una persona).

1. Copiar los `.pfx` (o `.p12`) a `testdata/real/certs/` (la carpeta ya existe en el repo, vacía).
2. Ejecutar:

   ```bash
   TD_REAL_PFX_PASSWORD='…' make test-real
   # con sello de tiempo (PAdES-B-T, o B-LT si la TSA está en la TSL de INDECOPI):
   TD_REAL_PFX_PASSWORD='…' TD_REAL_TSA_URL=http://… make test-real
   ```

3. Revisar `testdata/real/out/<certificado>/`:
   - `REPORT.md`: por caso, si la firma salió, si el diseño (cantidad de firmas, campos, V°B° y
     posición de cada sello) coincide con el esperado, y la validación con la TSL de INDECOPI en
     línea y revocación OCSP/CRL.
   - `<caso>[F].pdf`: el resultado con el certificado real.
   - `<caso>[F].esperado.pdf`: el resultado esperado (`testdata/test/golden/`, firmado por la 1.x con la
     PKI de prueba), para compararlos lado a lado.

Con la PKI de prueba (`make test-sign`, sin contraseña ni red) el resultado debe ser idéntico al
esperado; con un certificado real cambia solo el tamaño del sello, que se ajusta al nombre.

Los casos son los mismos de `testdata/test/golden/manifest.json`: firma (página por defecto, primera,
última, todas, lista, posición, carta, rotada, formulario, UTF-8, FAU, segunda firma), visto bueno
(simple, apilado y con orden), numerador y membrete, sobre los PDF de `testdata/pdf/source/`.
La prueba no corre en `cargo test` ni en la CI (`#[ignore]`).

# PKI de prueba (fir.p12, fau.p12)

Confianza: raíz de prueba (sin red). TSA: ninguna (PAdES-B-B).

| Caso                | Descripción                                        | Firma     | Diseño vs esperado | Validación                        |
| ------------------- | -------------------------------------------------- | --------- | ------------------ | --------------------------------- |
| `a4-default[F].pdf` | A4 1 página, page_mode por defecto (all)           | ✅ 1 pág. | ✅ igual           | ✅ válido, cadena de confianza ✅ |
| `3p-last[F].pdf`    | 3 páginas, solo la última                          | ✅ 1 pág. | ✅ igual           | ✅ válido, cadena de confianza ✅ |
| `3p-first[F].pdf`   | 3 páginas, solo la primera                         | ✅ 1 pág. | ✅ igual           | ✅ válido, cadena de confianza ✅ |
| `3p-all[F].pdf`     | 3 páginas, todas (una firma por página)            | ✅ 3 pág. | ✅ igual           | ✅ válido, cadena de confianza ✅ |
| `3p-list[F].pdf`    | 3 páginas, lista [1, 3]                            | ✅ 2 pág. | ✅ igual           | ✅ válido, cadena de confianza ✅ |
| `pos[F].pdf`        | Posición explícita stamp_x/stamp_y                 | ✅ 1 pág. | ✅ igual           | ✅ válido, cadena de confianza ✅ |
| `letter[F].pdf`     | Tamaño carta                                       | ✅ 1 pág. | ✅ igual           | ✅ válido, cadena de confianza ✅ |
| `rotated[F].pdf`    | Página con /Rotate 90                              | ✅ 1 pág. | ✅ igual           | ✅ válido, cadena de confianza ✅ |
| `form[F].pdf`       | PDF con AcroForm existente                         | ✅ 1 pág. | ✅ igual           | ✅ válido, cadena de confianza ✅ |
| `utf8[F].pdf`       | Texto con tildes y ñ en el sello                   | ✅ 1 pág. | ✅ igual           | ✅ válido, cadena de confianza ✅ |
| `fau[F].pdf`        | Certificado FAU (DNI en serialNumber)              | ✅ 1 pág. | ✅ igual           | ✅ válido, cadena de confianza ✅ |
| `vb[F].pdf`         | Visto bueno                                        | ✅ 1 pág. | ✅ igual           | ✅ válido, cadena de confianza ✅ |
| `num[F].pdf`        | Numerador (membrete_solo)                          | ✅ 1 pág. | ✅ igual           | ✅ válido, cadena de confianza ✅ |
| `membrete[F].pdf`   | Firma con membrete                                 | ✅ 1 pág. | ✅ igual           | ✅ válido, cadena de confianza ✅ |
| `a4-second[F].pdf`  | Segunda firma sobre un PDF ya firmado (local_path) | ✅ 1 pág. | ✅ igual           | ✅ válido, cadena de confianza ✅ |
| `vb-stack[F].pdf`   | Segundo visto bueno: se apila sobre el primero     | ✅ 1 pág. | ✅ igual           | ✅ válido, cadena de confianza ✅ |
| `vb-orden3[F].pdf`  | Visto bueno con vb_orden=3 (slot fijo)             | ✅ 1 pág. | ✅ igual           | ✅ válido, cadena de confianza ✅ |

**17/17** casos con la posición esperada y firma válida. El tamaño del sello se ajusta al texto (nombre del firmante).

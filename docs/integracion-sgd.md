# Integración Tramitedoc — Guía para IA

> Este documento describe cómo el SGD (Sistema de Gestión Documental) se integra con Tramitedoc Agent. Está diseñado para que una IA pueda entender rápidamente el contexto y ayudar a modificar o extender la integración.

---

## Arquitectura general

Tramitedoc expone **dos modos** de integración:

| Modo          | Cuándo usarlo                              | Protocolo                                 | Auth                 |
| ------------- | ------------------------------------------ | ----------------------------------------- | -------------------- |
| **WebSocket** | Firma con DNIe/token físico del usuario    | `ws://localhost:8765`                     | Sin auth (localhost) |
| **REST API**  | Firma con PFX remoto desde el servidor SGD | `https://api.firma.regionayacucho.gob.pe` | `Bearer tda_<key>`   |

El SGD usa **ambos** según el caso de uso. El WebSocket requiere el agente instalado en la PC del usuario (este repositorio). La REST API la sirve `tramitedoc-api`, que vive en su propio repositorio (con `docs/api-rest.md`), corre en la nube y no requiere nada instalado.

---

## Modo WebSocket — librería existente

La librería está en `agent-websocket/` con esta estructura:

```
agent-websocket/
├── constants.ts        # WS_URL, timeouts
├── types.ts            # Todos los tipos TypeScript
├── index.ts            # Re-exports
└── use-agent-websocket.ts  # Hook principal
```

### Hook: `useAgentWebSocket`

```typescript
import { useAgentWebSocket } from "@/lib/agent-websocket";

const {
  agentInfo, // { status, version, platform, documents_path }
  certificates, // Certificate[]
  isListingCertificates,
  certError,
  signingStatus, // "idle" | "signing" | "success" | "error"
  signResponse, // SignResponse | null
  listCertificates, // (can?: string) => void
  signDocument, // (req: SignRequest) => void
  signMembretoDocument, // (req: SignMembretoRequest) => void
  resetSigningStatus, // () => void
  downloadAndOpen, // (url, filename, subfolder?) => Promise
  readFile, // (filename, subfolder?) => Promise<{data: base64, size}>
  convertToPdf, // (filename, subfolder?) => Promise<{data: base64}>
  listDocumentSignatures, // (params) => Promise<DocumentSignature[]>
  validateDocument, // (params) => Promise<{valid, signatures[]}>
  sendAction, // genérico: (payload: object) => void
} = useAgentWebSocket();
```

### Patrón: verificar estado del agente

```typescript
if (agentInfo.status !== "connected") {
  return <AgentDisconnectedBanner />;
}
```

### Patrón: listar certificados y firmar con DNIe

```typescript
// 1. Listar certificados al montar el componente
useEffect(() => {
  if (agentInfo.status === "connected") {
    listCertificates();
  }
}, [agentInfo.status]);

// 2. Usuario selecciona certificado y firma
const handleSign = () => {
  signDocument({
    action: "sign_document",
    url: documento.url,
    filename: documento.nombre,
    certificate_id: selectedCert.id,
    pin: pinInput,
    cargo: usuario.cargo,
    motivo: "Aprobación",
    lugar: "Ayacucho, Peru",
    logo_url: institucion.logoUrl, // URL del logo institucional
    page_mode: "first",
    visto_bueno: false,
    stamp_x: 0,
    stamp_y: 0,
  });
};

// 3. Escuchar resultado
useEffect(() => {
  if (signingStatus === "success" && signResponse) {
    // signResponse.data = base64 del PDF firmado
    // signResponse.filename = "documento[F].pdf"
    // signResponse.pages_stamped = 1
    uploadSignedPdf(signResponse.data, signResponse.filename);
    resetSigningStatus();
  }
  if (signingStatus === "error") {
    showError(signResponse?.message);
    resetSigningStatus();
  }
}, [signingStatus, signResponse]);
```

### Patrón: firma de membrete (oficio/carta)

```typescript
signMembretoDocument({
  action: "sign_membrete_document",
  url: documento.url,
  filename: documento.nombre,
  certificate_id: selectedCert.id,
  pin: pinInput,
  cargo: usuario.cargo,
  logo_url: institucion.logoUrl,
  lugar_y_fecha: "Ayacucho, 29 de Mayo del 2026",
  nombre_doc: "OFICIO N° 000123-2026-GRA/GG",
});
// El resultado llega igual por signingStatus / signResponse
```

### Patrón: firma de visto bueno

```typescript
signDocument({
  action: "sign_document",
  // ... campos base igual que firma normal
  visto_bueno: true, // ← diferencia clave
  page_mode: "list",
  pages: [1, 3], // páginas específicas
  stamp_x: 0, // usa default (1% desde izquierda)
  stamp_y: 0, // usa default (85% desde arriba)
});
// Los sellos VB se apilan automáticamente si ya hay vistos buenos
```

### Patrón: abrir documento

```typescript
// Desde URL (descarga y abre con el visor del SO)
await downloadAndOpen(documento.url, documento.nombre, "2026");

// Desde base64 (cuando el SGD ya tiene el PDF en memoria)
sendAction({
  action: "open_base64_doc",
  filename: "documento.pdf",
  data: base64String,
  subfolder: "2026",
});
```

### Tipos relevantes

```typescript
// types.ts — los más usados en el SGD

interface Certificate {
  id: string; // usar en certificate_id al firmar
  common_name: string; // nombre para mostrar al usuario
  dni: string; // DNI del titular
  is_valid: boolean; // filtrar inválidos
  not_after: string; // fecha de vencimiento ISO
  source: "dnie" | "windows" | string;
}

interface SignRequest {
  action: "sign_document";
  url: string;
  filename: string;
  certificate_id: string;
  pin?: string;
  cargo: string;
  motivo: string;
  lugar: string;
  visto_bueno?: boolean;
  page_mode?: "all" | "first" | "last" | "list";
  pages?: number[]; // solo cuando page_mode = "list"
  logo_path?: string; // ruta local (agente desktop)
  logo_url?: string; // URL pública (recomendado en API mode)
  stamp_x: number; // 0 = default
  stamp_y: number; // 0 = default
}

interface SignResponse {
  status: "success" | "error";
  action: "sign_document" | "sign_membrete_document";
  filename?: string; // "doc[F].pdf"
  data?: string; // base64 del PDF firmado
  size?: number; // bytes
  pages_stamped?: number;
  message: string;
}

interface DocumentSignature {
  field_name: string; // "FirmaDigital1", "VistoDigital1"
  name: string; // nombre del firmante
  dni: string;
  is_visto_bueno: boolean;
  valid: boolean;
  date: string; // "20260601094049-05'00'"
  reason: string;
  location: string;
}
```

---

## Modo REST API — integración desde el servidor SGD

Usar cuando la firma se hace de forma desatendida o el SGD tiene acceso al PFX del firmante.

### Constantes a configurar en el SGD

```typescript
const TRAMITEDOC_API_URL = "https://api.firma.regionayacucho.gob.pe";
const TRAMITEDOC_API_KEY = process.env.TRAMITEDOC_API_KEY; // tda_xxx
```

### Patrón: firmar un documento

```typescript
async function firmarDocumento(params: { pdfUrl: string; filename: string; pfxUrl: string; pfxPassword: string; cargo: string; motivo: string; logoUrl: string; pageMode?: "first" | "last" | "all" | "list"; vistosBueno?: boolean }): Promise<{ blob: Blob; filename: string; pagesStamped: number }> {
  const response = await fetch(`${TRAMITEDOC_API_URL}/api/sign`, {
    method: "POST",
    headers: {
      Authorization: `Bearer ${TRAMITEDOC_API_KEY}`,
      "Content-Type": "application/json",
    },
    body: JSON.stringify({
      url: params.pdfUrl,
      filename: params.filename,
      pfx_url: params.pfxUrl,
      pfx_password: params.pfxPassword,
      cargo: params.cargo,
      motivo: params.motivo,
      lugar: "Ayacucho, Peru",
      logo_url: params.logoUrl,
      page_mode: params.pageMode ?? "first",
      visto_bueno: params.vistosBueno ?? false,
      stamp_x: 0,
      stamp_y: 0,
    }),
  });

  if (!response.ok) {
    const err = await response.json();
    throw new Error(err.detail ?? "Error al firmar documento");
  }

  return {
    blob: await response.blob(),
    filename: response.headers.get("X-Filename") ?? params.filename,
    pagesStamped: Number(response.headers.get("X-Pages-Stamped") ?? 1),
  };
}
```

### Patrón: firmar con membrete

```typescript
async function firmarMembrete(params: {
  pdfUrl: string;
  filename: string;
  pfxUrl: string;
  pfxPassword: string;
  cargo: string;
  logoUrl: string;
  lugarYFecha: string; // "Ayacucho, 29 de Mayo del 2026"
  nombreDoc: string; // "OFICIO N° 000123-2026-GRA/GG"
}): Promise<{ blob: Blob; filename: string }> {
  const response = await fetch(`${TRAMITEDOC_API_URL}/api/sign-membrete`, {
    method: "POST",
    headers: {
      Authorization: `Bearer ${TRAMITEDOC_API_KEY}`,
      "Content-Type": "application/json",
    },
    body: JSON.stringify({
      url: params.pdfUrl,
      filename: params.filename,
      pfx_url: params.pfxUrl,
      pfx_password: params.pfxPassword,
      cargo: params.cargo,
      logo_url: params.logoUrl,
      motivo: "Firma Digital",
      lugar: "Ayacucho, Peru",
      lugar_y_fecha: params.lugarYFecha,
      nombre_doc: params.nombreDoc,
    }),
  });

  if (!response.ok) {
    const err = await response.json();
    throw new Error(err.detail ?? "Error al firmar membrete");
  }

  return {
    blob: await response.blob(),
    filename: response.headers.get("X-Filename") ?? params.filename,
  };
}
```

### Headers de respuesta

| Header                | Ejemplo                             | Descripción                |
| --------------------- | ----------------------------------- | -------------------------- |
| `Content-Type`        | `application/pdf`                   | Siempre PDF binario        |
| `Content-Disposition` | `attachment; filename="doc[F].pdf"` | Nombre para descarga       |
| `X-Filename`          | `doc[F].pdf`                        | Nombre del archivo firmado |
| `X-Pages-Stamped`     | `3`                                 | Número de páginas firmadas |
| `Content-Length`      | `294987`                            | Tamaño en bytes            |

### Patrón: listar firmas de un documento

```typescript
async function listarFirmas(pdfUrl: string): Promise<{
  count: number;
  signatures: DocumentSignature[];
}> {
  const response = await fetch(`${TRAMITEDOC_API_URL}/api/signatures`, {
    method: "POST",
    headers: {
      Authorization: `Bearer ${TRAMITEDOC_API_KEY}`,
      "Content-Type": "application/json",
    },
    body: JSON.stringify({ url: pdfUrl, filename: "documento.pdf" }),
  });
  if (!response.ok) throw new Error((await response.json()).detail);
  return response.json();
}
```

### Patrón: validar firmas de un documento

```typescript
async function validarDocumento(pdfUrl: string): Promise<{
  valid: boolean;
  count: number;
  message: string;
  signatures: Array<
    DocumentSignature & {
      structural_valid: boolean;
      crypto_valid: boolean; // false si el documento se modificó después de firmarse
      trust_chain_verified: boolean; // cadena hasta una raíz de la TSL (no entra en `valid`)
      error: string;
    }
  >;
}> {
  const response = await fetch(`${TRAMITEDOC_API_URL}/api/validate`, {
    method: "POST",
    headers: {
      Authorization: `Bearer ${TRAMITEDOC_API_KEY}`,
      "Content-Type": "application/json",
    },
    body: JSON.stringify({ url: pdfUrl, filename: "documento.pdf" }),
  });
  if (!response.ok) throw new Error((await response.json()).detail);
  return response.json();
}
```

> **`/api/signatures`** → lista firmas con metadatos básicos (nombre, DNI, fecha, posición). No valida criptografía.
> **`/api/validate`** → igual pero verifica integridad, firma criptográfica, cadena de confianza y revocación de cada firma. Más lento.
>
> El servidor también expone gRPC (`proto/tramitedoc/v1`, `SigningService` y `DocumentService` con la misma API key en `authorization`) en el mismo puerto, para el backend del SGD.

### Manejo de errores REST

```typescript
if (!response.ok) {
  const body = await response.json();
  // body.detail contiene el mensaje de error

  switch (response.status) {
    case 401:
      // API key inválida, expirada o revocada
      break;
    case 403:
      // Dominio del pfx_url no está en la lista permitida para esta key
      break;
    case 500:
      // Error en la firma: PFX incorrecto, PDF corrupto, etc.
      break;
  }
}
```

---

## Flujo completo típico en el SGD

```
Usuario inicia firma
        │
        ▼
¿Firma desatendida con PFX? ──Sí──► REST API /api/sign
        │                                    │
        No                          PDF binario en response
        │                                    │
        ▼                           Subir al file server
Agente WebSocket conectado?
        │
       Sí
        │
        ▼
listCertificates() → usuario selecciona
        │
        ▼
signDocument() → signingStatus === "success"
        │
        ▼
signResponse.data (base64) → subir al file server
```

---

## Notas importantes para modificaciones

- **Nombre del archivo firmado:** siempre tiene el sufijo `[F]` antes de la extensión. Ej: `oficio.pdf` → `oficio[F].pdf`.
- **Logo:** preferir `logo_url` (URL pública) sobre `logo_path` (ruta local). Funciona en ambos modos.
- **Visto Bueno:** se apila automáticamente sobre VBs existentes. No hay que calcular posición manualmente.
- **page_mode `"list"`:** requiere el campo `pages: [1, 3, 5]` (base 1). Los otros modos ignoran `pages`.
- **WebSocket:** la respuesta llega por el estado `signingStatus` / `signResponse`, no como retorno de función (es fire-and-forget).
- **REST API:** la respuesta es PDF binario puro, no JSON. Los metadatos van en headers HTTP.
- **Esquema de la base:** al hacer deploy, el contenedor de `tramitedoc-api` aplica el esquema pendiente antes de levantar el servidor (repositorio `tramitedoc-api`).
- **Verificación sin agente:** `/api/signatures` y `/api/validate` no requieren el agente desktop instalado — corren en la nube igual que los endpoints de firma. Usar para mostrar estado de firmas en el SGD.
- **`/api/signatures` vs `/api/validate`:** usar `signatures` para mostrar quién firmó (UI rápida); usar `validate` solo cuando se necesita verificar integridad real (más lento por criptografía).

//! tramitedoc-api sign sessions over HTTPS: `GET …/document` and `POST …/complete` with `Authorization: Bearer <ticket>`.

use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};
use td_domain::model::{SESSION_PROTOCOL, SessionDocument, SessionPlacement};
use td_domain::ports::{BoxFuture, SignSessionClient};
use td_domain::{DomainError, Result};

use crate::{USER_AGENT, check_scheme, root_cause};

const TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Debug, Clone)]
pub struct HttpSessionClient {
    client: reqwest::Client,
}

impl HttpSessionClient {
    pub fn new() -> Result<Self> {
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(TIMEOUT)
            .build()
            .map_err(|e| DomainError::internal(format!("cliente HTTP: {e}")))?;
        Ok(Self { client })
    }
}

fn endpoint(api_url: &str, session_id: &str, tail: &str) -> Result<url::Url> {
    if session_id.is_empty()
        || !session_id
            .chars()
            .all(|c| c.is_ascii_hexdigit() || c == '-')
    {
        return Err(DomainError::invalid("session_id inválido"));
    }
    let base = api_url.trim_end_matches('/');
    check_scheme(&format!("{base}/api/sign-sessions/{session_id}/{tail}"))
}

/// Body as JSON; an API error becomes the matching domain error with its `detail`.
async fn json_of(resp: reqwest::Response) -> Result<Value> {
    let status = resp.status();
    let bytes = resp
        .bytes()
        .await
        .map_err(|e| DomainError::unavailable(format!("respuesta inválida de la API: {e}")))?;
    let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    if status.is_success() {
        return if body.is_object() {
            Ok(body)
        } else {
            Err(DomainError::unavailable("La API de firma no devolvió JSON"))
        };
    }
    let detail = body["detail"]
        .as_str()
        .unwrap_or("error de la API")
        .to_string();
    Err(match status.as_u16() {
        401 => DomainError::unauthenticated(detail),
        403 => DomainError::forbidden(detail),
        404 => DomainError::not_found(detail),
        409 => DomainError::conflict(detail),
        422 => DomainError::invalid(detail),
        _ => DomainError::unavailable(format!("HTTP {}: {detail}", status.as_u16())),
    })
}

fn send_err(e: reqwest::Error) -> DomainError {
    DomainError::unavailable(format!(
        "No se pudo contactar la API de firma: {}",
        root_cause(&e)
    ))
}

fn document(v: &Value) -> Result<SessionDocument> {
    let text = |k: &str| v[k].as_str().unwrap_or_default().to_string();
    let o = &v["options"];
    let opt = |k: &str| o[k].as_str().unwrap_or_default().to_string();
    let content = STANDARD
        .decode(v["content"].as_str().unwrap_or_default())
        .map_err(|_| DomainError::invalid("La API devolvió un documento que no es base64"))?;
    Ok(SessionDocument {
        session_id: text("session_id"),
        filename: text("filename"),
        expected_dni: text("expected_dni"),
        signer_name: text("signer_name"),
        content,
        visto_bueno: o["visto_bueno"].as_bool().unwrap_or(false),
        motivo: opt("motivo"),
        cargo: opt("cargo"),
        lugar: opt("lugar"),
        page_mode: opt("page_mode"),
        pages: int_list(&o["pages"]),
        stamp_x: o["stamp_x"].as_f64().unwrap_or(0.0),
        stamp_y: o["stamp_y"].as_f64().unwrap_or(0.0),
        vb_orden: o["vb_orden"].as_u64().unwrap_or(0) as u32,
        tsa_url: opt("tsa_url"),
        logo_url: opt("logo_url"),
        stamp_style: opt("stamp_style"),
        logo_label: o["logo_label"].as_bool().unwrap_or(false),
        logo_content: inline_logo(o),
        membrete: o["kind"].as_str() == Some("membrete"),
        lugar_y_fecha: opt("lugar_y_fecha"),
        nombre_doc: opt("nombre_doc"),
        placements: o["placements"]
            .as_array()
            .map(|a| a.iter().map(placement).collect())
            .unwrap_or_default(),
    })
}

fn int_list(v: &Value) -> Vec<i64> {
    v.as_array()
        .map(|a| a.iter().filter_map(Value::as_i64).collect())
        .unwrap_or_default()
}

fn placement(p: &Value) -> SessionPlacement {
    SessionPlacement {
        page_mode: p["page_mode"].as_str().unwrap_or_default().to_string(),
        pages: int_list(&p["pages"]),
        stamp_x: p["stamp_x"].as_f64().unwrap_or(0.0),
        stamp_y: p["stamp_y"].as_f64().unwrap_or(0.0),
    }
}

/// `logo_png_base64`; invalid base64 is ignored so the signature uses the normal logo.
fn inline_logo(o: &Value) -> Option<Vec<u8>> {
    let b64 = o["logo_png_base64"].as_str().map(str::trim)?;
    if b64.is_empty() {
        return None;
    }
    match STANDARD.decode(b64) {
        Ok(bytes) => Some(bytes),
        Err(e) => {
            tracing::warn!("logo_png_base64 inválido ({e}); se firma con el logo por defecto");
            None
        }
    }
}

impl SignSessionClient for HttpSessionClient {
    fn fetch<'a>(
        &'a self,
        api_url: &'a str,
        session_id: &'a str,
        ticket: &'a str,
    ) -> BoxFuture<'a, Result<SessionDocument>> {
        Box::pin(async move {
            let url = endpoint(api_url, session_id, "document")?;
            let resp = self
                .client
                .get(url)
                .bearer_auth(ticket)
                .header(
                    "X-Tramitedoc-Session-Protocol",
                    SESSION_PROTOCOL.to_string(),
                )
                .send()
                .await
                .map_err(send_err)?;
            document(&json_of(resp).await?)
        })
    }

    fn complete<'a>(
        &'a self,
        api_url: &'a str,
        session_id: &'a str,
        ticket: &'a str,
        signed: &'a [u8],
    ) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let url = endpoint(api_url, session_id, "complete")?;
            let resp = self
                .client
                .post(url)
                .bearer_auth(ticket)
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(json!({"content": STANDARD.encode(signed)}).to_string())
                .send()
                .await
                .map_err(send_err)?;
            let v = json_of(resp).await?;
            Ok(v["status"].as_str().unwrap_or_default().to_string())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(options: Value) -> SessionDocument {
        document(&json!({"session_id": "s-1", "filename": "a.pdf", "content": "JVBERg==", "options": options}))
            .unwrap()
    }

    #[test]
    fn reads_stamp_style_and_inline_logo() {
        let d = session(
            json!({"stamp_style": "recibido", "logo_png_base64": "iVBORw0K", "logo_label": true}),
        );
        assert!(d.logo_label);
        assert_eq!(d.stamp_style, "recibido");
        assert_eq!(d.logo_content.as_deref(), Some(&b"\x89PNG\r\n"[..]));
        assert_eq!(d.content, b"%PDF");
    }

    #[test]
    fn reads_protocol_2_letterhead_and_placements() {
        let d = session(
            json!({"kind": "membrete", "lugar_y_fecha": "Lima", "nombre_doc": "OFICIO N° 1"}),
        );
        assert!(d.membrete && d.placements.is_empty());
        assert_eq!(
            (d.lugar_y_fecha.as_str(), d.nombre_doc.as_str()),
            ("Lima", "OFICIO N° 1")
        );
        let d = session(json!({"placements": [
            {"page_mode": "list", "pages": [1, 2], "stamp_x": 0.1, "stamp_y": 0.8},
            {"page_mode": "last", "stamp_x": 0.6, "stamp_y": 0.1},
        ]}));
        assert!(!d.membrete);
        assert_eq!(d.placements.len(), 2);
        assert_eq!(d.placements[0].pages, [1, 2]);
        assert_eq!(
            (d.placements[1].page_mode.as_str(), d.placements[1].stamp_x),
            ("last", 0.6)
        );
        // Protocol 1 sessions: none of it.
        let d = session(json!({"page_mode": "first"}));
        assert!(!d.membrete && d.placements.is_empty());
    }

    #[test]
    fn missing_or_invalid_inline_logo_is_ignored() {
        let d = session(json!({}));
        assert!(!d.logo_label);
        assert_eq!((d.stamp_style.as_str(), d.logo_content), ("", None));
        assert_eq!(
            session(json!({"logo_png_base64": "no es base64!"})).logo_content,
            None
        );
        assert_eq!(session(json!({"logo_png_base64": ""})).logo_content, None);
    }
}

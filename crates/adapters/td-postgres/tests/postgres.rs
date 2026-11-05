//! Pruebas contra un PostgreSQL real.
//!
//! Solo corren con `TD_TEST_DATABASE_URL` (el CI de Linux levanta un servicio):
//! **la base indicada se borra por completo** al empezar.
//!
//!   docker run --rm -d -p 5433:5432 -e POSTGRES_PASSWORD=td postgres:16-alpine
//!   TD_TEST_DATABASE_URL=postgres://postgres:td@127.0.0.1:5433/postgres cargo test -p td-postgres

use sqlx::Executor;
use td_domain::server::*;
use td_postgres::Postgres;

async fn fresh() -> Option<Postgres> {
    let Ok(url) = std::env::var("TD_TEST_DATABASE_URL") else {
        eprintln!("TD_TEST_DATABASE_URL no definida: se omiten las pruebas de PostgreSQL");
        return None;
    };
    let pg = Postgres::connect(&url).await.expect("conexión");
    pg.pool()
        .execute("DROP SCHEMA public CASCADE; CREATE SCHEMA public;")
        .await
        .unwrap();
    Some(pg)
}

/// El esquema tal como lo dejan las versiones 1.x (`tramitedoc-agent migrate`
/// ejecuta los mismos archivos, sin registrarlos en `_sqlx_migrations`).
const LEGACY_SCHEMA: [&str; 2] = [
    include_str!("../migrations/0001_initial.sql"),
    include_str!("../migrations/0002_add_sub.sql"),
];

#[tokio::test]
async fn postgres_repository() {
    let Some(pg) = fresh().await else { return };

    // Base creada por la versión 1.x, con una key emitida por ella: sqlx migra
    // encima sin perder nada.
    for sql in LEGACY_SCHEMA {
        pg.pool().execute(sql).await.unwrap();
    }
    let legacy = "tda_".to_string() + &"ab".repeat(32);
    sqlx::query("INSERT INTO api_keys (name, key_hash) VALUES ('v1', $1)")
        .bind(td_application::server::hash_key(&legacy))
        .execute(pg.pool())
        .await
        .unwrap();
    pg.migrate().await.unwrap();
    pg.migrate().await.expect("idempotente");
    let found = pg
        .find_by_hash(&td_application::server::hash_key(&legacy))
        .await
        .unwrap()
        .expect("la key de la 1.x sigue valiendo");
    assert_eq!(found.name, "v1");
    assert!(found.is_active && !found.check_domains && found.expires_at.is_none());

    // Alta con opciones (la 1.x las ignoraba).
    let k = pg
        .insert(NewApiKey {
            name: "SGD".into(),
            key_hash: "h1".into(),
            check_domains: true,
            expires_at: Some(4_102_444_800_000_000), // 2100-01-01
        })
        .await
        .unwrap();
    assert!(k.check_domains);
    assert_eq!(k.expires_at, Some(4_102_444_800_000_000));
    assert!(k.last_used_at.is_none());
    assert_eq!(
        ApiKeyRepository::list(&pg).await.unwrap()[0].id,
        k.id,
        "más reciente primero"
    );

    pg.touch(&k.id).await.unwrap();
    assert!(pg.get(&k.id).await.unwrap().unwrap().last_used_at.is_some());

    // Actualización parcial y quitar la expiración.
    pg.update(
        &k.id,
        &ApiKeyUpdate {
            name: Some("SGD v2".into()),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let got = pg.get(&k.id).await.unwrap().unwrap();
    assert_eq!(
        (got.name.as_str(), got.check_domains, got.expires_at),
        ("SGD v2", true, Some(4_102_444_800_000_000))
    );
    pg.update(
        &k.id,
        &ApiKeyUpdate {
            expires_at: Some(None),
            check_domains: Some(false),
            ..Default::default()
        },
    )
    .await
    .unwrap();
    let got = pg.get(&k.id).await.unwrap().unwrap();
    assert_eq!((got.check_domains, got.expires_at), (false, None));

    // Dominios: propios, duplicados y globales.
    assert!(pg.add_domain(&k.id, "files.gob.pe").await.unwrap());
    assert!(!pg.add_domain(&k.id, "files.gob.pe").await.unwrap());
    assert!(pg.is_domain_allowed(&k.id, "files.gob.pe").await.unwrap());
    assert!(!pg.is_domain_allowed(&k.id, "otro.pe").await.unwrap());
    pg.pool()
        .execute("INSERT INTO allowed_domains (api_key_id, domain) VALUES (NULL, 'global.pe')")
        .await
        .unwrap();
    assert!(pg.is_domain_allowed(&k.id, "global.pe").await.unwrap());
    assert_eq!(
        pg.domains(&k.id).await.unwrap().len(),
        1,
        "los globales no se listan"
    );
    pg.remove_domain(&k.id, "files.gob.pe").await.unwrap();
    assert!(!pg.is_domain_allowed(&k.id, "files.gob.pe").await.unwrap());

    // Auditoría: más reciente primero, con el nombre de la key.
    for (i, ok) in [true, false, true].into_iter().enumerate() {
        pg.record(NewAuditEntry {
            api_key_id: Some(k.id.clone()),
            action: AuditAction::SignDocument,
            pfx_domain: Some("files.gob.pe".into()),
            pdf_hash: ok.then(|| format!("{i:064}")),
            pages_stamped: i as i32,
            success: ok,
            error: (!ok).then(|| "falló".into()),
        })
        .await
        .unwrap();
    }
    let audit = AuditLog::list(&pg, 2, 0).await.unwrap();
    assert_eq!(audit.len(), 2);
    assert_eq!(audit[0].pages_stamped, Some(2));
    assert_eq!(audit[0].key_name.as_deref(), Some("SGD v2"));
    assert_eq!(audit[1].error.as_deref(), Some("falló"));
    assert_eq!(AuditLog::list(&pg, 10, 2).await.unwrap().len(), 1);

    // Revocar una sola vez.
    assert!(pg.revoke(&k.id).await.unwrap());
    assert!(!pg.revoke(&k.id).await.unwrap());
    assert!(!pg.get(&k.id).await.unwrap().unwrap().is_active);
    assert!(
        pg.get("00000000-0000-0000-0000-000000000000")
            .await
            .unwrap()
            .is_none()
    );
    pg.close().await;
}

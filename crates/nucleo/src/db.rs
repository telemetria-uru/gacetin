//! PostgreSQL compartido por todos los servicios y nodos.
//! Las fechas siguen siendo TEXT con el mismo formato que en SQLite («YYYY-MM-DD HH:MM:SS» en UTC, o RFC 3339
//! en los artículos) para que comparaciones, JSON y la migración desde la versión de un solo nodo no cambien.
use rand::RngCore;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use std::time::Duration;

/// Hora actual en el formato de texto que usaba SQLite con `datetime('now')`.
pub const AHORA: &str = "to_char(now() AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI:SS')";

const SCHEMA: &str = r#"
CREATE OR REPLACE FUNCTION ahora_txt() RETURNS text LANGUAGE sql STABLE AS
  $$ SELECT to_char(now() AT TIME ZONE 'UTC', 'YYYY-MM-DD HH24:MI:SS') $$;
CREATE TABLE IF NOT EXISTS users (
  id BIGSERIAL PRIMARY KEY, username TEXT UNIQUE NOT NULL, display_name TEXT NOT NULL,
  pw_hash TEXT NOT NULL, salt TEXT NOT NULL, token TEXT UNIQUE NOT NULL, bio TEXT DEFAULT '',
  created TEXT DEFAULT ahora_txt(),
  tema TEXT DEFAULT 'clasico', idioma TEXT DEFAULT 'es', plan TEXT DEFAULT 'gratis', plan_hasta TEXT,
  kindle_email TEXT DEFAULT '', envio_activo BIGINT DEFAULT 0, envio_hora BIGINT DEFAULT 6, envio_tipo TEXT DEFAULT 'dia',
  ultimo_envio TEXT, envio_error TEXT, edicion_amigos BIGINT DEFAULT 1, edicion_ampliada BIGINT DEFAULT 0,
  palabras_silenciadas TEXT DEFAULT '', avatar_v BIGINT DEFAULT 0,
  pdf_email TEXT DEFAULT '', pdf_verificado BIGINT DEFAULT 0, pdf_codigo TEXT, pdf_codigo_expira BIGINT DEFAULT 0,
  pdf_intentos BIGINT DEFAULT 0, pdf_activo BIGINT DEFAULT 0, pdf_hora BIGINT DEFAULT 6, pdf_tipo TEXT DEFAULT 'dia',
  pdf_ultimo TEXT, pdf_error TEXT);
CREATE TABLE IF NOT EXISTS sessions (
  id TEXT PRIMARY KEY, user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  created TEXT DEFAULT ahora_txt());
CREATE TABLE IF NOT EXISTS feeds (
  id BIGSERIAL PRIMARY KEY, url TEXT UNIQUE NOT NULL, title TEXT, site_url TEXT, description TEXT,
  etag TEXT, modified TEXT, last_fetched TEXT, last_error TEXT,
  -- reparto del refresco entre réplicas del servicio de fuentes
  proximo_intento TIMESTAMPTZ, reservado_hasta TIMESTAMPTZ, reservado_por TEXT);
CREATE TABLE IF NOT EXISTS subscriptions (
  user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  feed_id BIGINT NOT NULL REFERENCES feeds(id) ON DELETE CASCADE,
  created TEXT DEFAULT ahora_txt(), ocultar_video BIGINT DEFAULT 0, ocultar_audio BIGINT DEFAULT 0,
  PRIMARY KEY (user_id, feed_id));
CREATE TABLE IF NOT EXISTS articles (
  id BIGSERIAL PRIMARY KEY, feed_id BIGINT NOT NULL REFERENCES feeds(id) ON DELETE CASCADE,
  guid TEXT NOT NULL, title TEXT NOT NULL, link TEXT, author TEXT, published TEXT,
  summary TEXT, content TEXT, image TEXT, has_video BIGINT DEFAULT 0, has_audio BIGINT DEFAULT 0,
  UNIQUE (feed_id, guid));
CREATE INDEX IF NOT EXISTS idx_articles_pub ON articles(published DESC);
CREATE INDEX IF NOT EXISTS idx_articles_title ON articles(title);
CREATE TABLE IF NOT EXISTS follows (
  follower_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  followee_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  created TEXT DEFAULT ahora_txt(), PRIMARY KEY (follower_id, followee_id));
CREATE TABLE IF NOT EXISTS recommendations (
  user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  article_id BIGINT NOT NULL REFERENCES articles(id) ON DELETE CASCADE,
  comment TEXT DEFAULT '', created TEXT DEFAULT ahora_txt(), PRIMARY KEY (user_id, article_id));
CREATE TABLE IF NOT EXISTS highlights (
  id BIGSERIAL PRIMARY KEY, user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  article_id BIGINT NOT NULL REFERENCES articles(id) ON DELETE CASCADE,
  text TEXT NOT NULL, note TEXT DEFAULT '', source TEXT DEFAULT 'web',
  created TEXT DEFAULT ahora_txt(), UNIQUE (user_id, article_id, text));
CREATE TABLE IF NOT EXISTS pagos (
  id TEXT PRIMARY KEY, user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  periodo TEXT NOT NULL, monto_centavos BIGINT NOT NULL, estado TEXT NOT NULL DEFAULT 'pendiente',
  tarjeta_ultimos4 TEXT, creado TEXT DEFAULT ahora_txt(), pagado TEXT);
CREATE TABLE IF NOT EXISTS reads (
  user_id BIGINT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  article_id BIGINT NOT NULL REFERENCES articles(id) ON DELETE CASCADE,
  created TEXT DEFAULT ahora_txt(), PRIMARY KEY (user_id, article_id));
-- Fotos de perfil: en la base y no en disco, para que cualquier réplica de imágenes las sirva
CREATE TABLE IF NOT EXISTS avatares (
  user_id BIGINT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE, datos BYTEA NOT NULL);
-- Límites de intentos compartidos por todas las réplicas (antes estaban en memoria de un solo proceso)
ALTER TABLE feeds ADD COLUMN IF NOT EXISTS ultimo_nodo TEXT;
CREATE TABLE IF NOT EXISTS limites (
  clave TEXT PRIMARY KEY, cuenta BIGINT NOT NULL, desde TIMESTAMPTZ NOT NULL);
"#;

/// Identificador del candado consultivo con el que solo una réplica aplica el esquema a la vez.
const CANDADO_ESQUEMA: i64 = 0x6761_6365_7469_6e01;

/// Conecta con reintentos (la base puede arrancar después que el servicio) y aplica el esquema.
pub async fn connect(url: &str) -> anyhow::Result<PgPool> {
    let max: u32 = std::env::var("DB_CONEXIONES").ok().and_then(|v| v.parse().ok()).unwrap_or(10);
    let mut espera = Duration::from_millis(500);
    let pool = loop {
        match PgPoolOptions::new().max_connections(max).acquire_timeout(Duration::from_secs(10)).connect(url).await {
            Ok(p) => break p,
            Err(e) if espera < Duration::from_secs(30) => {
                tracing::warn!("base de datos no disponible ({e}); reintento en {espera:?}");
                tokio::time::sleep(espera).await;
                espera *= 2;
            }
            Err(e) => return Err(e.into()),
        }
    };
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)").bind(CANDADO_ESQUEMA).execute(&mut *tx).await?;
    sqlx::raw_sql(SCHEMA).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(pool)
}

/// Límite de intentos distribuido: cuenta un intento para `clave` en la ventana y devuelve false si superó `max`.
/// Ante un error de la base se deja pasar (mejor no bloquear a nadie por una caída momentánea).
pub async fn permitir(pool: &PgPool, clave: &str, max: i64, ventana: Duration) -> bool {
    let segundos = ventana.as_secs_f64();
    let r: Result<i64, _> = sqlx::query_scalar(
        "INSERT INTO limites (clave, cuenta, desde) VALUES ($1, 1, now())
         ON CONFLICT (clave) DO UPDATE SET
           cuenta = CASE WHEN limites.desde < now() - make_interval(secs => $2) THEN 1 ELSE limites.cuenta + 1 END,
           desde  = CASE WHEN limites.desde < now() - make_interval(secs => $2) THEN now() ELSE limites.desde END
         RETURNING cuenta",
    )
    .bind(clave)
    .bind(segundos)
    .fetch_one(pool)
    .await;
    match r {
        Ok(n) => n <= max,
        Err(e) => {
            tracing::warn!("límite de intentos: {e}");
            true
        }
    }
}

/// scrypt con los mismos parámetros que `hashlib.scrypt` de la versión Python
/// (n=2^14, r=8, p=1, 64 bytes): las contraseñas existentes siguen valiendo.
pub fn hash_password(password: &str, salt_hex: &str) -> String {
    let salt = hex::decode(salt_hex).unwrap_or_default();
    let params = scrypt::Params::new(14, 8, 1, 64).expect("parámetros scrypt");
    let mut out = [0u8; 64];
    scrypt::scrypt(password.as_bytes(), &salt, &params, &mut out).expect("scrypt");
    hex::encode(out)
}

pub fn new_salt() -> String {
    let mut b = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut b);
    hex::encode(b)
}

pub fn check_password(password: &str, pw_hash: &str, salt: &str) -> bool {
    let calc = hash_password(password, salt);
    // comparación en tiempo constante
    calc.len() == pw_hash.len() && calc.bytes().zip(pw_hash.bytes()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
}

/// Equivalente a `secrets.token_urlsafe(n)`.
pub fn token_urlsafe(n: usize) -> String {
    use base64::Engine;
    let mut b = vec![0u8; n];
    rand::thread_rng().fill_bytes(&mut b);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b)
}

//! Consultas compartidas por los servicios de lectores y de ediciones.
use crate::epub::{self, Item, Social};
use crate::{ApiResult, User, clean, err};
use axum::http::StatusCode;
use serde_json::{Value, json};
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};
use std::collections::HashMap;
use unicode_normalization::UnicodeNormalization;

// ---------- utilidades de filas ----------

pub fn s(row: &PgRow, col: &str) -> Value {
    row.try_get::<Option<String>, _>(col).ok().flatten().map(Value::String).unwrap_or(Value::Null)
}
pub fn n(row: &PgRow, col: &str) -> i64 {
    row.try_get::<Option<i64>, _>(col).ok().flatten().unwrap_or(0)
}
pub fn txt(row: &PgRow, col: &str) -> String {
    row.try_get::<Option<String>, _>(col).ok().flatten().unwrap_or_default()
}
pub fn sin_tildes(s: &str) -> String {
    s.to_lowercase().nfd().filter(|c| !unicode_normalization::char::is_combining_mark(*c)).collect()
}
pub fn since(days: i64) -> String {
    (chrono::Utc::now() - chrono::Duration::days(days)).to_rfc3339()
}

pub const POR_PAGINA: usize = 24;
pub const TOPE_KINDLE: usize = 200;

pub fn coincide(terms: &[String], texto: &str) -> bool {
    let hay = sin_tildes(texto);
    terms.iter().all(|t| hay.contains(t.as_str()))
}

/// Recorta una lista a la página pedida: (elementos, total, página, páginas)
pub fn paginar(items: Vec<Value>, pagina: usize) -> (Vec<Value>, usize, usize, usize) {
    let total = items.len();
    let paginas = total.div_ceil(POR_PAGINA).max(1);
    let pagina = pagina.clamp(1, paginas);
    let page = items.into_iter().skip((pagina - 1) * POR_PAGINA).take(POR_PAGINA).collect();
    (page, total, pagina, paginas)
}

const ITEM_COLS: &str = "a.id, a.title, a.link, a.author, a.published, a.summary, a.content, a.image, f.title AS feed_title";

/// Palabras sueltas, en minúscula, sin comodines de SQL, máximo 30.
pub fn limpiar_palabras(texto: &str) -> Vec<String> {
    let mut v: Vec<String> = texto
        .split(|c| c == ',' || c == '\n')
        .map(|w| w.trim().to_lowercase().replace(['%', '_'], ""))
        .filter(|w| !w.is_empty() && w.chars().count() <= 40)
        .collect();
    let mut vistas = std::collections::HashSet::new();
    v.retain(|w| vistas.insert(w.clone()));
    v.truncate(30);
    v
}

/// Palabras silenciadas del usuario (solo cuentan mientras tenga el plan de pago).
async fn palabras_activas(pool: &PgPool, uid: i64) -> Vec<String> {
    let fila = sqlx::query("SELECT palabras_silenciadas, (plan = 'pro' AND (plan_hasta IS NULL OR plan_hasta > ahora_txt()))::int::int8 AS pro FROM users WHERE id = $1")
        .bind(uid)
        .fetch_optional(pool)
        .await
        .ok()
        .flatten();
    let Some(f) = fila else { return vec![] };
    if crate::cobro_activo() && n(&f, "pro") != 1 {
        return vec![];
    }
    limpiar_palabras(&txt(&f, "palabras_silenciadas"))
}

pub async fn own_articles(pool: &PgPool, uid: i64, days: i64, limit: i64) -> sqlx::Result<Vec<Item>> {
    let palabras = palabras_activas(pool, uid).await;
    let filtro: String = (0..palabras.len())
        .map(|i| format!(" AND lower(a.title || ' ' || COALESCE(a.summary, '')) NOT LIKE '%' || ${}::text || '%'", i + 4))
        .collect();
    let sql = format!(
        "SELECT {ITEM_COLS}, NULL::text AS recommended_by, NULL::text AS comment FROM articles a JOIN feeds f ON f.id = a.feed_id
         JOIN subscriptions s ON s.feed_id = a.feed_id AND s.user_id = $1
         WHERE a.published >= $2 AND NOT (s.ocultar_video = 1 AND a.has_video = 1) AND NOT (s.ocultar_audio = 1 AND a.has_audio = 1){filtro}
         ORDER BY a.published DESC LIMIT $3"
    );
    let mut q = sqlx::query_as::<_, Item>(&sql).bind(uid).bind(since(days)).bind(limit);
    for w in &palabras {
        q = q.bind(w);
    }
    q.fetch_all(pool).await
}

pub async fn friends_recommendations(pool: &PgPool, uid: i64, limit: i64) -> sqlx::Result<Vec<(Item, String, String)>> {
    let rows = sqlx::query(&format!(
        "SELECT {ITEM_COLS}, u.display_name AS recommended_by, u.username AS rec_user, r.comment, r.created AS rec_at
         FROM recommendations r JOIN follows fo ON fo.followee_id = r.user_id AND fo.follower_id = $1
         JOIN users u ON u.id = r.user_id JOIN articles a ON a.id = r.article_id JOIN feeds f ON f.id = a.feed_id
         ORDER BY r.created DESC LIMIT $2"
    ))
    .bind(uid)
    .bind(limit)
    .fetch_all(pool)
    .await?;
    let mut out = Vec::new();
    for r in rows {
        let item: Item = sqlx::FromRow::from_row(&r)?;
        out.push((item, txt(&r, "rec_user"), txt(&r, "rec_at")));
    }
    Ok(out)
}

pub async fn friends_highlights(pool: &PgPool, uid: i64, limit: i64) -> sqlx::Result<Vec<PgRow>> {
    sqlx::query(
        "SELECT h.text, h.note, h.created, u.display_name, u.username, a.id AS article_id, a.title
         FROM highlights h JOIN follows fo ON fo.followee_id = h.user_id AND fo.follower_id = $1
         JOIN users u ON u.id = h.user_id JOIN articles a ON a.id = h.article_id
         ORDER BY h.created DESC LIMIT $2",
    )
    .bind(uid)
    .bind(limit)
    .fetch_all(pool)
    .await
}

pub async fn article_social(pool: &PgPool, article_id: i64, exclude: i64) -> sqlx::Result<(Vec<Value>, Vec<Value>)> {
    let recs = sqlx::query(
        "SELECT u.display_name AS name, u.username, r.comment FROM recommendations r JOIN users u ON u.id = r.user_id
         WHERE r.article_id = $1 AND u.id != $2 ORDER BY r.created DESC",
    )
    .bind(article_id)
    .bind(exclude)
    .fetch_all(pool)
    .await?
    .iter()
    .map(|r| json!({"name": txt(r, "name"), "username": txt(r, "username"), "comment": txt(r, "comment")}))
    .collect();
    let hls = sqlx::query(
        "SELECT u.display_name AS name, u.username, h.text, h.note FROM highlights h JOIN users u ON u.id = h.user_id
         WHERE h.article_id = $1 AND u.id != $2 ORDER BY h.created DESC",
    )
    .bind(article_id)
    .bind(exclude)
    .fetch_all(pool)
    .await?
    .iter()
    .map(|r| json!({"name": txt(r, "name"), "username": txt(r, "username"), "text": txt(r, "text"), "note": txt(r, "note")}))
    .collect();
    Ok((recs, hls))
}

pub async fn article_by_title(pool: &PgPool, uid: i64, title: &str) -> sqlx::Result<Option<PgRow>> {
    sqlx::query(
        "SELECT a.id, a.title, f.title AS feed_title FROM articles a JOIN feeds f ON f.id = a.feed_id
         LEFT JOIN subscriptions s ON s.feed_id = a.feed_id AND s.user_id = $1
         WHERE a.title = $2 ORDER BY (s.user_id IS NOT NULL) DESC, a.published DESC LIMIT 1",
    )
    .bind(uid)
    .bind(title.trim())
    .fetch_optional(pool)
    .await
}

pub async fn upsert_recommendation(pool: &PgPool, uid: i64, aid: i64, comment: &str) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO recommendations (user_id, article_id, comment) VALUES ($1, $2, $3)
         ON CONFLICT (user_id, article_id) DO UPDATE SET comment = excluded.comment",
    )
    .bind(uid)
    .bind(aid)
    .bind(crate::trunc(comment, 280))
    .execute(pool)
    .await?;
    Ok(())
}

pub fn item_json(a: &Item, entradilla: usize) -> Value {
    let base = a.summary.as_deref().filter(|s| !s.is_empty()).or(a.content.as_deref()).unwrap_or("");
    json!({"id": a.id, "title": a.title, "feed_title": a.feed_title, "author": a.author, "published": a.published,
           "image": a.image, "link": a.link, "entradilla": clean::text(base, Some(entradilla))})
}

/// Todo lo que necesita una edición: artículos propios, recomendados por amigos y la actividad social de cada uno.
pub struct DatosEdicion {
    pub articles: Vec<Item>,
    pub friends: Vec<Item>,
    pub social: HashMap<i64, Social>,
}

pub async fn datos_edicion(pool: &PgPool, user: &User, tipo: &str, dias: Option<i64>) -> ApiResult<DatosEdicion> {
    let Some((_, dias_tipo, limite, _)) = epub::tipo(tipo) else {
        return Err(err(StatusCode::BAD_REQUEST, "tipo debe ser dia, semana o mes"));
    };
    let dias = dias.unwrap_or(dias_tipo).clamp(1, 31);
    let ampliada: i64 = sqlx::query_scalar("SELECT COALESCE(edicion_ampliada, 0) FROM users WHERE id = $1").bind(user.id).fetch_one(pool).await?;
    let limite = if ampliada == 1 && user.es_pro() { (limite * 2).min(TOPE_KINDLE as i64) } else { limite };
    let articles = own_articles(pool, user.id, dias, limite).await?;
    let con_amigos: i64 = sqlx::query_scalar("SELECT COALESCE(edicion_amigos, 1) FROM users WHERE id = $1").bind(user.id).fetch_one(pool).await?;
    let friends: Vec<Item> =
        if con_amigos == 1 { friends_recommendations(pool, user.id, 10).await?.into_iter().map(|(i, _, _)| i).collect() } else { Vec::new() };
    let mut social: HashMap<i64, Social> = HashMap::new();
    for a in articles.iter().chain(&friends) {
        let (recs, hls) = article_social(pool, a.id, user.id).await?;
        social.insert(
            a.id,
            Social {
                recs: recs.iter().map(|r| (r["name"].as_str().unwrap_or("").into(), r["comment"].as_str().unwrap_or("").into())).collect(),
                hls: hls
                    .iter()
                    .map(|h| (h["name"].as_str().unwrap_or("").into(), h["text"].as_str().unwrap_or("").into(), h["note"].as_str().unwrap_or("").into()))
                    .collect(),
            },
        );
    }
    Ok(DatosEdicion { articles, friends, social })
}

//! Descarga, lectura y guardado de feeds RSS/Atom, autodescubrimiento y detección de vídeo/audio.
use crate::Estado as AppState;
use regex::Regex;
use scraper::{Html, Selector};
use sqlx::{PgPool as SqlitePool, Row};
use std::sync::LazyLock;
use std::time::Duration;

/// Nos identificamos con una dirección donde cada autor puede ver qué hacemos y pedir su retirada.
pub fn user_agent() -> String {
    let base = std::env::var("GACETIN_PUBLIC_URL").unwrap_or_default();
    if base.is_empty() { "Gacetin/0.2 (lector RSS social)".into() } else { format!("Gacetin/0.2 (+{}/autores)", base.trim_end_matches('/')) }
}

/// Añade parámetros UTM a un enlace al original para que el autor vea en sus analíticas las visitas que le enviamos.
/// No toca enlaces que ya traen `utm_source`.
pub fn con_utm(link: &str, campana: &str) -> String {
    let Ok(mut u) = url::Url::parse(link) else { return link.to_string() };
    if !matches!(u.scheme(), "http" | "https") || u.query_pairs().any(|(k, _)| k == "utm_source") {
        return link.to_string();
    }
    u.query_pairs_mut().append_pair("utm_source", "gacetin").append_pair("utm_medium", "lector").append_pair("utm_campaign", campana);
    u.to_string()
}

/// Sitios que pidieron no aparecer en Gacetín (`GACETIN_BLOQUEADOS=ejemplo.com,otro.org`, incluye sus subdominios).
pub fn bloqueado(direccion: &str) -> bool {
    let lista = std::env::var("GACETIN_BLOQUEADOS").unwrap_or_default();
    let host = url::Url::parse(direccion).or_else(|_| url::Url::parse(&format!("https://{direccion}"))).ok().and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_lowercase()));
    let Some(host) = host else { return false };
    lista.split(',').map(|d| d.trim().trim_start_matches("www.").to_lowercase()).filter(|d| !d.is_empty()).any(|d| host == d || host.ends_with(&format!(".{d}")))
}
const REFRESH: Duration = Duration::from_secs(30 * 60);

static IMG_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)<img[^>]+src=["']([^"']+)"#).unwrap());
static YT_URL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)https?://(?:www\.|m\.)?(?:youtube(?:-nocookie)?\.com/(?:watch\?v=|embed/|shorts/)|youtu\.be/)([A-Za-z0-9_-]{11})"#).unwrap()
});
static EMBED_BLOCK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)<figure[^>]*wp-block-embed[^>]*>.*?</figure>|<iframe[^>]*>.*?</iframe>|<iframe[^>]*/>"#).unwrap()
});
static VIDEO_HOSTS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)youtube\.com|youtube-nocookie\.com|youtu\.be|vimeo\.com|dailymotion|twitch\.tv|tiktok\.com").unwrap()
});
static AUDIO_HOSTS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)spotify\.com/(?:embed/)?(?:episode|show)|soundcloud\.com|anchor\.fm|podcasts\.apple\.com|ivoox\.com").unwrap()
});

pub fn client() -> reqwest::Client {
    crate::red::proteger(reqwest::Client::builder())
        .user_agent(user_agent())
        .timeout(Duration::from_secs(20))
        .build()
        .expect("cliente http")
}

fn youtube_card(id: &str) -> String {
    let url = format!("https://www.youtube.com/watch?v={id}");
    format!(
        r#"<figure><a href="{url}"><img src="https://img.youtube.com/vi/{id}/hqdefault.jpg" alt="Miniatura del vídeo"/></a><figcaption><a href="{url}">▶ Ver el vídeo en YouTube</a></figcaption></figure>"#
    )
}

/// Los vídeos incrustados no funcionan en el Kindle ni en la portada: miniatura + enlace.
pub fn videos_to_cards(content: &str) -> String {
    let flat = content.replace("&amp;", "&");
    let fallback = YT_URL.captures(&flat).map(|c| c[1].to_string());
    let mut used = false;
    EMBED_BLOCK
        .replace_all(content, |caps: &regex::Captures| {
            let block = &caps[0];
            if let Some(c) = YT_URL.captures(&block.replace("&amp;", "&")) {
                return youtube_card(&c[1]);
            }
            if let Some(id) = &fallback {
                if !used && block.to_lowercase().contains("youtube") {
                    used = true;
                    return youtube_card(id);
                }
            }
            block.to_string()
        })
        .into_owned()
}

/// (tiene_vídeo, tiene_audio): solo lo incrustado o adjunto, no un simple enlace en el texto.
fn media_kinds(entry: &feed_rs::model::Entry, raw: &str) -> (bool, bool) {
    let (mut video, mut audio) = (false, false);
    for m in EMBED_BLOCK.find_iter(raw) {
        let b = m.as_str();
        video |= VIDEO_HOSTS.is_match(b) || b.contains("is-type-video");
        audio |= AUDIO_HOSTS.is_match(b) || b.contains("is-type-audio");
    }
    let low = raw.to_lowercase();
    video |= low.contains("<video");
    audio |= low.contains("<audio") || low.contains("wp-block-audio");
    for media in &entry.media {
        for c in &media.content {
            let t = c.content_type.as_ref().map(|m| m.to_string()).unwrap_or_default();
            video |= t.starts_with("video/");
            audio |= t.starts_with("audio/");
        }
    }
    (video, audio)
}

fn entry_image(entry: &feed_rs::model::Entry, content: &str) -> Option<String> {
    for media in &entry.media {
        for c in &media.content {
            let is_img = c.content_type.as_ref().map(|m| m.to_string().starts_with("image/")).unwrap_or(true);
            if let (Some(u), true) = (&c.url, is_img) {
                return Some(u.to_string());
            }
        }
        if let Some(t) = media.thumbnails.first() {
            return Some(t.image.uri.clone());
        }
    }
    IMG_RE.captures(content).map(|c| html_escape::decode_html_entities(&c[1]).into_owned())
}

/// Actualiza un feed; devuelve cuántos artículos nuevos guardó.
pub async fn fetch(state: &AppState, feed_id: i64) -> anyhow::Result<usize> {
    let pool = &state.db;
    let Some(row) = sqlx::query("SELECT url, etag, modified FROM feeds WHERE id = $1").bind(feed_id).fetch_optional(pool).await?
    else {
        return Ok(0);
    };
    let url: String = row.get("url");
    let now = chrono::Utc::now().to_rfc3339();
    if !crate::red::permitida(&url) {
        set_error(pool, feed_id, &now, "dirección no permitida").await;
        return Ok(0);
    }
    let mut req = state.http.get(&url);
    if let Some(e) = row.get::<Option<String>, _>("etag") {
        req = req.header("If-None-Match", e);
    }
    if let Some(m) = row.get::<Option<String>, _>("modified") {
        req = req.header("If-Modified-Since", m);
    }
    let res = match req.send().await {
        Ok(r) => r,
        Err(e) => {
            set_error(pool, feed_id, &now, &e.to_string()).await;
            return Ok(0);
        }
    };
    if res.status() == reqwest::StatusCode::NOT_MODIFIED {
        sqlx::query("UPDATE feeds SET last_fetched = $1, last_error = NULL WHERE id = $2").bind(&now).bind(feed_id).execute(pool).await?;
        return Ok(0);
    }
    if !res.status().is_success() {
        set_error(pool, feed_id, &now, &format!("HTTP {}", res.status().as_u16())).await;
        return Ok(0);
    }
    let etag = header(&res, "etag");
    let modified = header(&res, "last-modified");
    let final_url = res.url().to_string();
    let bytes = res.bytes().await?;
    // Todo lo que hace falta del feed se copia a datos simples antes de volver a esperar (await):
    // el resultado del parser no se puede mover entre hilos.
    let parsed = feed_rs::parser::Builder::new().base_uri(Some(&final_url)).build().parse(&bytes[..]).map(|f| {
        let site = f.links.iter().find(|l| l.rel.as_deref() != Some("self")).map(|l| l.href.clone());
        let title = f.title.as_ref().map(|t| t.content.clone());
        let desc = f.description.as_ref().map(|t| t.content.clone());
        let entries: Vec<EntryData> = f.entries.iter().take(50).filter_map(entry_data).collect();
        (site, title, desc, entries)
    });
    let (site, feed_title, feed_desc, entries) = match parsed {
        Ok(p) => p,
        Err(e) => {
            set_error(pool, feed_id, &now, &format!("feed inválido: {e}")).await;
            return Ok(0);
        }
    };
    sqlx::query(
        "UPDATE feeds SET title = COALESCE($1, title), site_url = COALESCE($2, site_url), description = COALESCE($3, description),
         etag = $4, modified = $5, last_fetched = $6, last_error = NULL WHERE id = $7",
    )
    .bind(feed_title)
    .bind(site)
    .bind(feed_desc)
    .bind(etag)
    .bind(modified)
    .bind(&now)
    .bind(feed_id)
    .execute(pool)
    .await?;

    let mut new = 0;
    for e in entries {
        let EntryData { guid, title, link, author, published, summary, content, image, has_video, has_audio } = e;

        // Mismo artículo si coincide el guid o el enlace (la versión Python identificaba distinto algunos feeds)
        let existing: Option<i64> = sqlx::query_scalar(
            "SELECT id FROM articles WHERE feed_id = $1 AND (guid = $2 OR (link IS NOT NULL AND link = $3)) LIMIT 1",
        )
        .bind(feed_id)
        .bind(&guid)
        .bind(&link)
        .fetch_optional(pool)
        .await?;
        match existing {
            Some(id) => {
                // Si el autor edita el post se actualiza; la fecha original se conserva.
                sqlx::query(
                    "UPDATE articles SET title = $1, link = $2, author = $3, summary = $4, content = $5, image = $6,
                     has_video = $7, has_audio = $8 WHERE id = $9",
                )
                .bind(&title).bind(&link).bind(&author).bind(&summary).bind(&content).bind(&image)
                .bind(has_video as i64).bind(has_audio as i64).bind(id)
                .execute(pool)
                .await?;
            }
            None => {
                sqlx::query(
                    "INSERT INTO articles (feed_id, guid, title, link, author, published, summary, content, image, has_video, has_audio)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)",
                )
                .bind(feed_id).bind(&guid).bind(&title).bind(&link).bind(&author).bind(&published)
                .bind(&summary).bind(&content).bind(&image).bind(has_video as i64).bind(has_audio as i64)
                .execute(pool)
                .await?;
                new += 1;
            }
        }
    }
    Ok(new)
}

struct EntryData {
    guid: String,
    title: String,
    link: Option<String>,
    author: Option<String>,
    published: String,
    summary: String,
    content: String,
    image: Option<String>,
    has_video: bool,
    has_audio: bool,
}

fn entry_data(e: &feed_rs::model::Entry) -> Option<EntryData> {
    let summary = e.summary.as_ref().map(|t| t.content.clone()).unwrap_or_default();
    let body = e.content.as_ref().and_then(|c| c.body.clone()).unwrap_or_default();
    let raw = if body.is_empty() { summary.clone() } else { body };
    let (has_video, has_audio) = media_kinds(e, &raw);
    let content = videos_to_cards(&raw);
    let link = e.links.iter().find(|l| l.rel.as_deref().is_none_or(|r| r == "alternate")).map(|l| l.href.clone());
    let guid = if e.id.is_empty() { link.clone().unwrap_or_default() } else { e.id.clone() };
    if guid.is_empty() {
        return None;
    }
    let title = e.title.as_ref().map(|t| t.content.trim().to_string()).filter(|t| !t.is_empty()).unwrap_or("(sin título)".into());
    let published = e.published.or(e.updated).unwrap_or_else(chrono::Utc::now).format("%Y-%m-%dT%H:%M:%S%:z").to_string();
    let author = e.authors.first().map(|a| a.name.clone());
    let image = entry_image(e, &content);
    Some(EntryData { guid, title, link, author, published, summary, content, image, has_video, has_audio })
}

fn header(res: &reqwest::Response, name: &str) -> Option<String> {
    res.headers().get(name).and_then(|v| v.to_str().ok()).map(String::from)
}

async fn set_error(pool: &SqlitePool, id: i64, now: &str, err: &str) {
    let err: String = err.chars().take(300).collect();
    let _ = sqlx::query("UPDATE feeds SET last_fetched = $1, last_error = $2 WHERE id = $3").bind(now).bind(err).bind(id).execute(pool).await;
}

async fn is_feed(http: &reqwest::Client, url: &str) -> Option<String> {
    if !crate::red::permitida(url) {
        return None;
    }
    let res = http.get(url).timeout(Duration::from_secs(8)).send().await.ok()?;
    if !res.status().is_success() {
        return None;
    }
    let final_url = res.url().to_string();
    let bytes = res.bytes().await.ok()?;
    let ok = feed_rs::parser::parse(&bytes[..]).map(|f| !f.entries.is_empty() || f.title.is_some()).unwrap_or(false);
    ok.then_some(final_url)
}

const FEED_TYPES: &[&str] = &[
    "application/rss+xml", "application/atom+xml", "application/feed+json", "application/json",
    "application/xml", "text/xml", "application/rdf+xml",
];
const COMMON_PATHS: &[&str] = &[
    "/feed", "/feed/", "/rss", "/rss.xml", "/feed.xml", "/atom.xml", "/index.xml", "/blog/feed", "/blog/rss.xml", "/?feed=rss2",
];

/// URL del feed: la misma si ya lo es, la que anuncia la página, o una ruta habitual.
pub async fn discover(http: &reqwest::Client, input: &str) -> Option<String> {
    let mut url = input.trim().to_string();
    if !url.contains("://") {
        url = format!("https://{url}");
    }
    if !crate::red::permitida(&url) {
        return None;
    }
    let res = http.get(&url).send().await.ok();
    let mut base = url.clone();
    if let Some(res) = res {
        if res.status().is_success() {
            base = res.url().to_string();
            let bytes = res.bytes().await.unwrap_or_default();
            let es_feed = feed_rs::parser::parse(&bytes[..]).map(|f| !f.entries.is_empty() || f.title.is_some()).unwrap_or(false);
            if es_feed {
                return Some(base);
            }
            // <link rel="alternate" type="application/rss+xml"> — el principal antes que el de comentarios
            let mut links: Vec<(String, bool)> = {
                let html = Html::parse_document(&String::from_utf8_lossy(&bytes));
                let sel = Selector::parse("link[rel~=alternate][href]").unwrap();
                html.select(&sel)
                    .filter(|l| {
                        let t = l.value().attr("type").unwrap_or("").to_lowercase();
                        FEED_TYPES.contains(&t.split(';').next().unwrap_or("").trim())
                    })
                    .map(|l| {
                        let href = l.value().attr("href").unwrap_or("").to_string();
                        let title = l.value().attr("title").unwrap_or("").to_lowercase();
                        let comentarios = title.contains("coment") || href.to_lowercase().contains("comment");
                        (href, comentarios)
                    })
                    .collect()
            };
            links.sort_by_key(|l| l.1);
            for (href, _) in links {
                if let Ok(abs) = url::Url::parse(&base).and_then(|b| b.join(&href)) {
                    if let Some(f) = is_feed(http, abs.as_str()).await {
                        return Some(f);
                    }
                }
            }
        }
    }
    let parsed = url::Url::parse(&base).ok()?;
    let root = format!("{}://{}", parsed.scheme(), parsed.host_str()?);
    let trimmed = base.trim_end_matches('/').to_string();
    let prefixes: Vec<&str> = if trimmed == root { vec![&root] } else { vec![&trimmed, &root] };
    for prefix in prefixes {
        for path in COMMON_PATHS {
            if let Some(f) = is_feed(http, &format!("{prefix}{path}")).await {
                return Some(f);
            }
        }
    }
    None
}

/// Añade (o reutiliza) un feed y lo descarga. Devuelve su id.
pub async fn add_feed(state: &AppState, input: &str) -> anyhow::Result<i64> {
    if bloqueado(input) {
        anyhow::bail!("Este sitio pidió no aparecer en Gacetín");
    }
    // Si ya conocemos ese blog (misma URL de feed o mismo sitio), se reutiliza sin volver a descubrirlo:
    // el autodescubrimiento puede tardar mucho con sitios lentos.
    if let Some(id) = known_feed(&state.db, input).await {
        return Ok(id);
    }
    let url = discover(&state.http, input).await.unwrap_or_else(|| input.trim().to_string());
    sqlx::query("INSERT INTO feeds (url) VALUES ($1) ON CONFLICT DO NOTHING").bind(&url).execute(&state.db).await?;
    let id: i64 = sqlx::query_scalar("SELECT id FROM feeds WHERE url = $1").bind(&url).fetch_one(&state.db).await?;
    fetch(state, id).await?;
    let _ = sqlx::query("UPDATE feeds SET proximo_intento = now() + make_interval(secs => $2) WHERE id = $1").bind(id).bind(REFRESH.as_secs_f64()).execute(&state.db).await;
    Ok(id)
}

fn host(u: &str) -> Option<String> {
    let u = if u.contains("://") { u.to_string() } else { format!("https://{}", u.trim()) };
    url::Url::parse(&u).ok()?.host_str().map(|h| h.trim_start_matches("www.").to_lowercase())
}

async fn known_feed(pool: &SqlitePool, input: &str) -> Option<i64> {
    let input = input.trim();
    if let Ok(Some(id)) = sqlx::query_scalar::<_, i64>("SELECT id FROM feeds WHERE url = $1 AND title IS NOT NULL").bind(input).fetch_optional(pool).await {
        return Some(id);
    }
    // Mismo sitio: solo si se escribió la web (sin ruta), no una URL de feed concreta
    let parsed = url::Url::parse(&if input.contains("://") { input.to_string() } else { format!("https://{input}") }).ok()?;
    if parsed.path().trim_matches('/').len() > 0 {
        return None;
    }
    let h = host(input)?;
    let rows: Vec<(i64, Option<String>, String)> =
        sqlx::query_as("SELECT id, site_url, url FROM feeds WHERE title IS NOT NULL").fetch_all(pool).await.ok()?;
    rows.into_iter()
        .find(|(_, site, url)| site.as_deref().and_then(host).as_deref() == Some(h.as_str()) || host(url).as_deref() == Some(h.as_str()))
        .map(|(id, _, _)| id)
}

/// Retirada: se borran los feeds (y sus artículos) de los sitios bloqueados.
async fn retirar_bloqueados(state: &AppState) {
    let todos: Vec<(i64, String)> = sqlx::query_as("SELECT id, url FROM feeds").fetch_all(&state.db).await.unwrap_or_default();
    for (id, url) in todos {
        if bloqueado(&url) {
            let _ = sqlx::query("DELETE FROM feeds WHERE id = $1").bind(id).execute(&state.db).await;
            tracing::info!("feed {id} retirado (sitio bloqueado)");
        }
    }
}

/// Reserva hasta `lote` feeds pendientes para este nodo. `FOR UPDATE SKIP LOCKED` hace que dos réplicas
/// nunca reserven el mismo feed; la reserva caduca a los 10 minutos por si la réplica cae a mitad del trabajo.
async fn reservar(state: &AppState, lote: i64) -> sqlx::Result<Vec<i64>> {
    sqlx::query_scalar(
        "UPDATE feeds SET reservado_hasta = now() + interval '10 minutes', reservado_por = $1
         WHERE id IN (
           SELECT id FROM feeds
           WHERE id IN (SELECT feed_id FROM subscriptions)
             AND (proximo_intento IS NULL OR proximo_intento <= now())
             AND (reservado_hasta IS NULL OR reservado_hasta < now())
           ORDER BY proximo_intento NULLS FIRST
           LIMIT $2
           FOR UPDATE SKIP LOCKED)
         RETURNING id",
    )
    .bind(&state.nodo)
    .bind(lote)
    .fetch_all(&state.db)
    .await
}

/// Refresco repartido entre las réplicas del servicio de fuentes: cada una reserva un lote, lo descarga
/// y programa el siguiente intento a los 30 minutos.
pub fn start_background_refresh(state: AppState) {
    tokio::spawn(async move {
        let mut ultima_retirada = std::time::Instant::now() - REFRESH;
        loop {
            if ultima_retirada.elapsed() >= REFRESH {
                retirar_bloqueados(&state).await;
                ultima_retirada = std::time::Instant::now();
            }
            let ids = match reservar(&state, 5).await {
                Ok(ids) => ids,
                Err(e) => {
                    tracing::warn!("reserva de feeds: {e}");
                    Vec::new()
                }
            };
            for id in &ids {
                match fetch(&state, *id).await {
                    Ok(n) => tracing::info!(feed = id, nuevos = n, nodo = %state.nodo, "feed refrescado"),
                    Err(e) => tracing::warn!("feed {id}: {e}"),
                }
                let _ = sqlx::query("UPDATE feeds SET proximo_intento = now() + make_interval(secs => $2), reservado_hasta = NULL, reservado_por = NULL, ultimo_nodo = $3 WHERE id = $1")
                    .bind(id)
                    .bind(REFRESH.as_secs_f64())
                    .bind(&state.nodo)
                    .execute(&state.db)
                    .await;
            }
            // Con trabajo pendiente se sigue enseguida; si no, se espera un poco antes de mirar otra vez.
            if ids.is_empty() {
                tokio::time::sleep(Duration::from_secs(10)).await;
            }
        }
    });
}

//! Servicio de fuentes: alta, importación y filtros de los feeds de cada lector, y refresco periódico
//! repartido entre réplicas (cada una reserva lotes con `FOR UPDATE SKIP LOCKED`).
use axum::http::StatusCode;
use nucleo::consultas::{coincide, n, paginar, s, sin_tildes, TOPE_KINDLE};
use nucleo::rpc::{fuentes_server::{Fuentes, FuentesServer}, Peticion, Vista};
use nucleo::{err, feeds, vista, ApiResult, Estado, PeticionExt};
use serde::Deserialize;
use serde_json::{json, Value};
use tonic::{Request, Response, Status};

#[derive(Clone)]
struct Servicio {
    st: Estado,
}

type R = ApiResult<Value>;

macro_rules! rpcs {
    ($($metodo:ident => $f:path),* $(,)?) => {
        #[tonic::async_trait]
        impl Fuentes for Servicio {
            $(
                async fn $metodo(&self, r: Request<Peticion>) -> Result<Response<Vista>, Status> {
                    vista($f(&self.st, r.into_inner()).await?)
                }
            )*
        }
    };
}

rpcs! {
    listar => listar,
    anadir => anadir,
    importar => importar,
    seguir => seguir,
    quitar => quitar,
    filtros => filtros,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    nucleo::servidor::iniciar_logs("fuentes");
    let st = Estado::desde_entorno().await?;
    if std::env::var("FUENTES_SIN_REFRESCO").as_deref() != Ok("1") {
        feeds::start_background_refresh(st.clone());
    }
    let rutas = tonic::service::Routes::new(FuentesServer::new(Servicio { st: st.clone() }));
    nucleo::servidor::servir(st, rutas, &["gacetin.Fuentes"], "0.0.0.0:50052", "0.0.0.0:9052").await
}

async fn listar(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    let mias: Vec<Value> = sqlx::query(
        "SELECT f.id, f.title, f.url, f.site_url, f.description, f.last_error, s.ocultar_video, s.ocultar_audio,
                (SELECT COUNT(*) FROM articles WHERE feed_id = f.id AND has_video = 1) AS n_video,
                (SELECT COUNT(*) FROM articles WHERE feed_id = f.id AND has_audio = 1) AS n_audio,
                (SELECT COUNT(*) FROM articles WHERE feed_id = f.id) AS n,
                (SELECT COUNT(*) FROM subscriptions WHERE feed_id = f.id) AS lectores
         FROM feeds f JOIN subscriptions s ON s.feed_id = f.id WHERE s.user_id = $1 ORDER BY lower(f.title)",
    )
    .bind(user.id)
    .fetch_all(&st.db)
    .await?
    .iter()
    .map(|r| {
        json!({"id": n(r, "id"), "title": s(r, "title"), "url": s(r, "url"), "site_url": s(r, "site_url"),
               "description": s(r, "description"), "last_error": s(r, "last_error"),
               "ocultar_video": n(r, "ocultar_video") != 0, "ocultar_audio": n(r, "ocultar_audio") != 0,
               "n_video": n(r, "n_video"), "n_audio": n(r, "n_audio"), "n": n(r, "n"), "lectores": n(r, "lectores")})
    })
    .collect();
    let terms: Vec<String> = sin_tildes(p.param("q").unwrap_or("")).split_whitespace().map(String::from).collect();
    let mias: Vec<Value> = mias
        .into_iter()
        .filter(|f| coincide(&terms, &format!("{} {} {}", f["title"].as_str().unwrap_or(""), f["url"].as_str().unwrap_or(""), f["description"].as_str().unwrap_or(""))))
        .collect();
    let pagina = p.param("pagina").and_then(|v| v.parse::<usize>().ok());
    let limite_populares: i64 = if pagina.is_some() { 12 } else { 30 };
    let populares: Vec<Value> = sqlx::query(
        "SELECT f.id, f.title, f.url, f.site_url, f.description, COUNT(s.user_id) AS lectores FROM feeds f JOIN subscriptions s ON s.feed_id = f.id
         WHERE f.id NOT IN (SELECT feed_id FROM subscriptions WHERE user_id = $1) GROUP BY f.id ORDER BY lectores DESC LIMIT $2",
    )
    .bind(user.id)
    .bind(limite_populares)
    .fetch_all(&st.db)
    .await?
    .iter()
    .map(|r| json!({"id": n(r, "id"), "title": s(r, "title"), "url": s(r, "url"), "site_url": s(r, "site_url"),
                   "description": s(r, "description"), "lectores": n(r, "lectores")}))
    .collect();
    match pagina {
        Some(pg) => {
            let (mias, total, pagina, paginas) = paginar(mias, pg);
            Ok(json!({"mias": mias, "populares": populares, "total": total, "pagina": pagina, "paginas": paginas}))
        }
        None => Ok(json!({"mias": mias.into_iter().take(TOPE_KINDLE).collect::<Vec<_>>(), "populares": populares})),
    }
}

#[derive(Deserialize)]
struct UrlIn {
    url: String,
}

/// Da de alta (o reutiliza) un feed y suscribe al lector. Devuelve el título, o None si no es un feed.
async fn alta(st: &Estado, uid: i64, url: &str) -> anyhow::Result<Option<(i64, String)>> {
    let fid = feeds::add_feed(st, url).await?;
    let title: Option<String> = sqlx::query_scalar("SELECT title FROM feeds WHERE id = $1").bind(fid).fetch_one(&st.db).await?;
    let Some(title) = title else {
        sqlx::query("DELETE FROM feeds WHERE id = $1 AND id NOT IN (SELECT feed_id FROM subscriptions)").bind(fid).execute(&st.db).await?;
        return Ok(None);
    };
    sqlx::query("INSERT INTO subscriptions (user_id, feed_id) VALUES ($1, $2) ON CONFLICT DO NOTHING").bind(uid).bind(fid).execute(&st.db).await?;
    Ok(Some((fid, title)))
}

async fn anadir(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    let b: UrlIn = p.json()?;
    if feeds::bloqueado(&b.url) {
        return Err(err(StatusCode::FORBIDDEN, "Este sitio pidió no aparecer en Gacetín"));
    }
    match alta(st, user.id, &b.url).await? {
        Some((id, title)) => Ok(json!({"ok": true, "id": id, "title": title})),
        None => Err(err(StatusCode::BAD_REQUEST, "No encontré un feed RSS en esa dirección. Si conoces la URL exacta del feed, escríbela.")),
    }
}

#[derive(Deserialize)]
struct ImportarIn {
    urls: Vec<String>,
}

/// Importación masiva (TXT, CSV u OPML: la web extrae las direcciones). 4 en paralelo, máx. 100.
async fn importar(st: &Estado, p: Peticion) -> R {
    use futures::stream::{self, StreamExt};
    let user = p.usuario()?;
    let b: ImportarIn = p.json()?;
    let mut urls: Vec<String> = Vec::new();
    for u in b.urls.iter().map(|u| u.trim().to_string()).filter(|u| !u.is_empty()) {
        if !urls.contains(&u) {
            urls.push(u);
        }
    }
    if urls.len() > 100 {
        return Err(err(StatusCode::BAD_REQUEST, "Como máximo 100 fuentes por importación"));
    }
    let mut resultados: Vec<(usize, Value)> = stream::iter(urls.into_iter().enumerate())
        .map(|(i, url)| async move {
            let v = match alta(st, user.id, &url).await {
                Ok(Some((_, title))) => json!({"url": url, "ok": true, "title": title}),
                Ok(None) => json!({"url": url, "ok": false, "error": "no encontré un feed RSS"}),
                Err(_) => json!({"url": url, "ok": false, "error": "no se pudo descargar"}),
            };
            (i, v)
        })
        .buffer_unordered(4)
        .collect()
        .await;
    resultados.sort_by_key(|(i, _)| *i);
    let ok = resultados.iter().filter(|(_, v)| v["ok"] == true).count();
    Ok(json!({"importadas": ok, "resultados": resultados.into_iter().map(|(_, v)| v).collect::<Vec<_>>()}))
}

async fn seguir(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    sqlx::query("INSERT INTO subscriptions (user_id, feed_id) SELECT $1, id FROM feeds WHERE id = $2 ON CONFLICT DO NOTHING")
        .bind(user.id)
        .bind(p.param_i64("id")?)
        .execute(&st.db)
        .await?;
    Ok(json!({"ok": true}))
}

async fn quitar(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    sqlx::query("DELETE FROM subscriptions WHERE user_id = $1 AND feed_id = $2").bind(user.id).bind(p.param_i64("id")?).execute(&st.db).await?;
    Ok(json!({"ok": true}))
}

#[derive(Deserialize)]
struct FiltrosIn {
    #[serde(default)]
    video: bool,
    #[serde(default)]
    audio: bool,
}

async fn filtros(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    let b: FiltrosIn = p.json()?;
    sqlx::query("UPDATE subscriptions SET ocultar_video = $1, ocultar_audio = $2 WHERE user_id = $3 AND feed_id = $4")
        .bind(b.video as i64)
        .bind(b.audio as i64)
        .bind(user.id)
        .bind(p.param_i64("id")?)
        .execute(&st.db)
        .await?;
    Ok(json!({"ok": true}))
}

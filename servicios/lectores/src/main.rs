//! Servicio de lectores: cuentas y sesiones, portada, artículos, recomendaciones, subrayados,
//! lectores que se siguen y plan de pago. Es el dueño de la identidad: la pasarela le pide
//! `Autenticar` en cada petición y adjunta el usuario a las llamadas a los demás servicios.
mod plan;

use axum::http::StatusCode;
use nucleo::consultas::{self, coincide, n, paginar, s, sin_tildes, txt, TOPE_KINDLE};
use nucleo::rpc::{self, lectores_server::{Lectores, LectoresServer}, Credencial, Peticion, Usuario, Vista};
use nucleo::{db, epub, err, feeds, trunc, vista, ApiResult, Estado, PeticionExt, User, USER_COLS};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::Row;
use std::time::Duration;
use tonic::{Request, Response, Status};

#[derive(Clone)]
struct Servicio {
    st: Estado,
}

type R = ApiResult<Value>;

/// Genera la implementación del trait gRPC: cada RPC llama a su función `async fn(&Estado, Peticion) -> R`.
macro_rules! rpcs {
    ($($metodo:ident => $f:path),* $(,)?) => {
        #[tonic::async_trait]
        impl Lectores for Servicio {
            async fn autenticar(&self, r: Request<Credencial>) -> Result<Response<Usuario>, Status> {
                Ok(Response::new(autenticar(&self.st, r.into_inner()).await?))
            }
            async fn exportar_subrayados(&self, r: Request<Peticion>) -> Result<Response<rpc::Archivo>, Status> {
                let (datos, nombre) = exportar_subrayados(&self.st, r.into_inner()).await?;
                nucleo::archivo(datos, "text/markdown; charset=utf-8", &nombre)
            }
            $(
                async fn $metodo(&self, r: Request<Peticion>) -> Result<Response<Vista>, Status> {
                    vista($f(&self.st, r.into_inner()).await?)
                }
            )*
        }
    };
}

rpcs! {
    registrar => registro,
    entrar => entrar,
    salir => salir,
    yo => yo,
    ajustes => ajustes,
    portada => portada,
    articulo => articulo,
    articulo_por_titulo => articulo_por_titulo,
    recomendar => recomendar,
    no_recomendar => no_recomendar,
    recomendar_kindle => recomendar_kindle,
    no_recomendar_kindle => no_recomendar_kindle,
    subrayar => subrayar,
    borrar_subrayado => borrar_subrayado,
    subrayados_kindle => subrayados_kindle,
    actividad => actividad,
    listar_lectores => lectores,
    seguir => seguir,
    dejar => dejar,
    perfil => perfil,
    editar_perfil => editar_perfil,
    kindle => kindle,
    nuevo_token => nuevo_token,
    plan => plan::estado,
    checkout => plan::checkout,
    ver_pago => plan::ver_pago,
    confirmar_pago => plan::confirmar,
    cancelar_plan => plan::cancelar,
    guardar_envio => plan::guardar_envio,
    pedir_codigo_pdf => plan::pedir_codigo,
    confirmar_correo_pdf => plan::confirmar_correo,
    guardar_pdf => plan::guardar_pdf,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    nucleo::servidor::iniciar_logs("lectores");
    let st = Estado::desde_entorno().await?;
    let rutas = tonic::service::Routes::new(LectoresServer::new(Servicio { st: st.clone() }));
    nucleo::servidor::servir(st, rutas, &["gacetin.Lectores"], "0.0.0.0:50051", "0.0.0.0:9051").await
}

// ---------- identidad ----------

/// Usuario por token (Kindle) o por id de sesión (cookie de la web).
async fn autenticar(st: &Estado, c: Credencial) -> ApiResult<Usuario> {
    let user = if !c.token.is_empty() {
        sqlx::query_as::<_, User>(&format!("SELECT {USER_COLS} FROM users WHERE token = $1")).bind(&c.token).fetch_optional(&st.db).await?
    } else if !c.sesion.is_empty() {
        let cols = USER_COLS.replace("id, ", "u.id, ").replace("plan", "u.plan");
        sqlx::query_as::<_, User>(&format!("SELECT {cols} FROM sessions s JOIN users u ON u.id = s.user_id WHERE s.id = $1"))
            .bind(&c.sesion)
            .fetch_optional(&st.db)
            .await?
    } else {
        None
    };
    user.map(|u| Usuario::from(&u)).ok_or_else(|| err(StatusCode::UNAUTHORIZED, "token inválido"))
}

async fn nueva_sesion(st: &Estado, uid: i64) -> R {
    let sid = db::token_urlsafe(32);
    sqlx::query("INSERT INTO sessions (id, user_id) VALUES ($1, $2)").bind(&sid).bind(uid).execute(&st.db).await?;
    Ok(json!({"ok": true, "sid": sid}))
}

/// Límites por IP configurables: en el laboratorio el generador de carga entra con muchos usuarios desde una sola IP.
fn limite(var: &str, defecto: i64) -> i64 {
    std::env::var(var).ok().and_then(|v| v.parse().ok()).unwrap_or(defecto)
}

fn auth_error(codigo: &'static str, msg: &str) -> nucleo::ApiError {
    nucleo::ApiError(StatusCode::BAD_REQUEST, msg.to_string(), Some(codigo))
}

async fn registro(st: &Estado, p: Peticion) -> R {
    if !db::permitir(&st.db, &format!("reg:{}", p.ip), limite("LIMITE_REGISTRO_IP", 10), Duration::from_secs(3600)).await {
        return Err(auth_error("demasiados", "Demasiados intentos. Prueba de nuevo en una hora"));
    }
    if std::env::var("GACETIN_ALLOW_SIGNUP").as_deref() == Ok("0") {
        return Err(auth_error("cerrado", "El registro está cerrado"));
    }
    let username = p.param("username").map(|u| u.trim().to_lowercase()).unwrap_or_default();
    let password = p.param("password").unwrap_or_default().to_string();
    let valid = (3..=20).contains(&username.len()) && username.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if !valid || password.chars().count() < 8 {
        return Err(auth_error("registro", "Usuario de 3 a 20 letras minúsculas, números o «_» y contraseña de al menos 8 caracteres"));
    }
    let display = trunc(p.param("display_name").unwrap_or(""), 60);
    let salt = db::new_salt();
    let pw = tokio::task::spawn_blocking({
        let (password, salt) = (password.clone(), salt.clone());
        move || db::hash_password(&password, &salt)
    })
    .await
    .map_err(|e| anyhow::anyhow!(e))?;
    let id: Option<i64> = sqlx::query_scalar(
        "INSERT INTO users (username, display_name, pw_hash, salt, token) VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (username) DO NOTHING RETURNING id",
    )
    .bind(&username)
    .bind(if display.is_empty() { username.clone() } else { display })
    .bind(pw)
    .bind(salt)
    .bind(db::token_urlsafe(24))
    .fetch_optional(&st.db)
    .await?;
    match id {
        Some(id) => nueva_sesion(st, id).await,
        None => Err(nucleo::ApiError(StatusCode::CONFLICT, "Ese usuario ya existe".into(), Some("existe"))),
    }
}

async fn entrar(st: &Estado, p: Peticion) -> R {
    let username = p.param("username").map(|u| u.trim().to_lowercase()).unwrap_or_default();
    let password = p.param("password").unwrap_or_default().to_string();
    let ventana = Duration::from_secs(900);
    if !db::permitir(&st.db, &format!("login:u:{username}"), 8, ventana).await || !db::permitir(&st.db, &format!("login:ip:{}", p.ip), limite("LIMITE_ENTRAR_IP", 30), ventana).await {
        return Err(auth_error("demasiados", "Demasiados intentos. Prueba de nuevo en 15 minutos"));
    }
    let row = sqlx::query("SELECT id, pw_hash, salt FROM users WHERE username = $1").bind(&username).fetch_optional(&st.db).await?;
    let Some(row) = row else { return Err(auth_error("login", "Usuario o contraseña incorrectos")) };
    let (hash, salt) = (txt(&row, "pw_hash"), txt(&row, "salt"));
    let ok = tokio::task::spawn_blocking(move || db::check_password(&password, &hash, &salt)).await.unwrap_or(false);
    if !ok {
        return Err(auth_error("login", "Usuario o contraseña incorrectos"));
    }
    nueva_sesion(st, n(&row, "id")).await
}

async fn salir(st: &Estado, p: Peticion) -> R {
    if let Some(sid) = p.param("sid").filter(|s| !s.is_empty()) {
        sqlx::query("DELETE FROM sessions WHERE id = $1").bind(sid).execute(&st.db).await?;
    }
    Ok(json!({"ok": true}))
}

async fn yo(_st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    Ok(json!({"username": user.username, "display_name": user.display_name, "tema": user.tema(), "idioma": user.idioma()}))
}

async fn kindle(_st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    Ok(json!({"token": user.token, "username": user.username}))
}

async fn nuevo_token(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    let token = db::token_urlsafe(24);
    sqlx::query("UPDATE users SET token = $1 WHERE id = $2").bind(&token).bind(user.id).execute(&st.db).await?;
    Ok(json!({"token": token}))
}

// ---------- ajustes ----------

#[derive(Deserialize)]
struct AjustesIn {
    tema: Option<String>,
    idioma: Option<String>,
    edicion_amigos: Option<bool>,
    edicion_ampliada: Option<bool>,
    palabras_silenciadas: Option<String>,
}

async fn ajustes(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    let a: AjustesIn = p.json()?;
    if let Some(t) = &a.tema {
        if !epub::TEMAS.contains(&t.as_str()) {
            return Err(err(StatusCode::BAD_REQUEST, "Tema desconocido"));
        }
        sqlx::query("UPDATE users SET tema = $1 WHERE id = $2").bind(t).bind(user.id).execute(&st.db).await?;
    }
    if a.edicion_ampliada.is_some() || a.palabras_silenciadas.is_some() {
        if !user.es_pro() {
            return Err(err(StatusCode::PAYMENT_REQUIRED, "Esta opción es del plan de pago"));
        }
        if let Some(v) = a.edicion_ampliada {
            sqlx::query("UPDATE users SET edicion_ampliada = $1 WHERE id = $2").bind(v as i64).bind(user.id).execute(&st.db).await?;
        }
        if let Some(w) = &a.palabras_silenciadas {
            let limpias = consultas::limpiar_palabras(w).join(", ");
            sqlx::query("UPDATE users SET palabras_silenciadas = $1 WHERE id = $2").bind(limpias).bind(user.id).execute(&st.db).await?;
        }
    }
    if let Some(v) = a.edicion_amigos {
        sqlx::query("UPDATE users SET edicion_amigos = $1 WHERE id = $2").bind(v as i64).bind(user.id).execute(&st.db).await?;
    }
    if let Some(i) = &a.idioma {
        if !epub::IDIOMAS.contains(&i.as_str()) {
            return Err(err(StatusCode::BAD_REQUEST, "Idioma desconocido"));
        }
        sqlx::query("UPDATE users SET idioma = $1 WHERE id = $2").bind(i).bind(user.id).execute(&st.db).await?;
    }
    Ok(json!({"ok": true}))
}

// ---------- portada y artículos ----------

async fn portada(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    let articles = consultas::own_articles(&st.db, user.id, 30, 40).await?;
    let recs: Vec<Value> = consultas::friends_recommendations(&st.db, user.id, 6)
        .await?
        .into_iter()
        .map(|(i, username, _)| {
            json!({"id": i.id, "title": i.title, "feed_title": i.feed_title, "name": i.recommended_by, "username": username,
                   "comment": i.comment.unwrap_or_default()})
        })
        .collect();
    let hls: Vec<Value> = consultas::friends_highlights(&st.db, user.id, 5)
        .await?
        .iter()
        .map(|h| json!({"name": txt(h, "display_name"), "username": txt(h, "username"), "text": txt(h, "text"), "id": n(h, "article_id"), "title": txt(h, "title")}))
        .collect();
    let n_feeds: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM subscriptions WHERE user_id = $1").bind(user.id).fetch_one(&st.db).await?;
    let list: Vec<Value> = articles.iter().enumerate().map(|(i, a)| consultas::item_json(a, if i == 0 { 320 } else { 180 })).collect();
    Ok(json!({"articles": list, "recs": recs, "hls": hls, "n_feeds": n_feeds}))
}

async fn articulo(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    let id = p.param_i64("id")?;
    let a = sqlx::query(
        "SELECT a.id, a.title, a.link, a.author, a.published, a.summary, a.content, a.image, f.title AS feed_title, f.site_url
         FROM articles a JOIN feeds f ON f.id = a.feed_id WHERE a.id = $1",
    )
    .bind(id)
    .fetch_optional(&st.db)
    .await?
    .ok_or_else(|| err(StatusCode::NOT_FOUND, "artículo no encontrado"))?;
    sqlx::query("INSERT INTO reads (user_id, article_id) VALUES ($1, $2) ON CONFLICT DO NOTHING").bind(user.id).bind(id).execute(&st.db).await?;
    let content = txt(&a, "content");
    let html = nucleo::clean::clean(if content.is_empty() { txt(&a, "summary") } else { content }.as_str(), true);
    let recs: Vec<Value> = sqlx::query(
        "SELECT u.display_name, u.username, r.comment FROM recommendations r JOIN users u ON u.id = r.user_id
         WHERE r.article_id = $1 ORDER BY r.created DESC",
    )
    .bind(id)
    .fetch_all(&st.db)
    .await?
    .iter()
    .map(|r| json!({"name": txt(r, "display_name"), "username": txt(r, "username"), "comment": txt(r, "comment")}))
    .collect();
    let hls: Vec<Value> = sqlx::query(
        "SELECT h.id, h.text, h.note, h.source, h.user_id, u.display_name, u.username FROM highlights h
         JOIN users u ON u.id = h.user_id WHERE h.article_id = $1 ORDER BY h.created DESC",
    )
    .bind(id)
    .fetch_all(&st.db)
    .await?
    .iter()
    .map(|r| {
        json!({"id": n(r, "id"), "text": txt(r, "text"), "note": txt(r, "note"), "source": txt(r, "source"),
               "mine": n(r, "user_id") == user.id, "name": txt(r, "display_name"), "username": txt(r, "username")})
    })
    .collect();
    let mine: Option<Option<String>> = sqlx::query_scalar("SELECT comment FROM recommendations WHERE user_id = $1 AND article_id = $2")
        .bind(user.id)
        .bind(id)
        .fetch_optional(&st.db)
        .await?;
    let link: Option<String> = a.try_get("link").ok().flatten();
    Ok(json!({
        "article": {"id": id, "title": txt(&a, "title"), "link": s(&a, "link"),
                    "link_utm": link.map(|l| feeds::con_utm(&l, "articulo")), "author": s(&a, "author"),
                    "published": s(&a, "published"), "feed_title": s(&a, "feed_title"), "site_url": s(&a, "site_url"), "html": html},
        "recs": recs, "hls": hls,
        "mine": mine.map(|c| json!({"comment": c.unwrap_or_default()})),
    }))
}

async fn articulo_por_titulo(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    let titulo = p.param("titulo").unwrap_or_default();
    let a = consultas::article_by_title(&st.db, user.id, titulo).await?.ok_or_else(|| err(StatusCode::NOT_FOUND, "artículo no encontrado"))?;
    let aid = n(&a, "id");
    let mine: Option<Option<String>> = sqlx::query_scalar("SELECT comment FROM recommendations WHERE user_id = $1 AND article_id = $2")
        .bind(user.id)
        .bind(aid)
        .fetch_optional(&st.db)
        .await?;
    let (recs, hls) = consultas::article_social(&st.db, aid, user.id).await?;
    Ok(json!({
        "id": aid, "title": txt(&a, "title"), "feed": s(&a, "feed_title"),
        "recomendado": mine.is_some(), "mi_comentario": mine.flatten().unwrap_or_default(),
        "recs": recs, "hls": hls,
    }))
}

// ---------- recomendaciones y subrayados ----------

#[derive(Deserialize)]
struct ComentarioIn {
    #[serde(default)]
    comment: String,
}

async fn recomendar(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    let c: ComentarioIn = p.json()?;
    consultas::upsert_recommendation(&st.db, user.id, p.param_i64("id")?, &c.comment).await?;
    Ok(json!({"ok": true}))
}

async fn no_recomendar(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    sqlx::query("DELETE FROM recommendations WHERE user_id = $1 AND article_id = $2").bind(user.id).bind(p.param_i64("id")?).execute(&st.db).await?;
    Ok(json!({"ok": true}))
}

#[derive(Deserialize)]
struct CapituloIn {
    chapter: String,
    #[serde(default)]
    comment: String,
}

async fn recomendar_kindle(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    let c: CapituloIn = p.json()?;
    let id: Option<i64> = sqlx::query_scalar("SELECT id FROM articles WHERE title = $1 ORDER BY published DESC LIMIT 1")
        .bind(c.chapter.trim())
        .fetch_optional(&st.db)
        .await?;
    let id = id.ok_or_else(|| err(StatusCode::NOT_FOUND, "artículo no encontrado"))?;
    consultas::upsert_recommendation(&st.db, user.id, id, &c.comment).await?;
    Ok(json!({"ok": true}))
}

async fn no_recomendar_kindle(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    let c: CapituloIn = p.json()?;
    if let Some(row) = consultas::article_by_title(&st.db, user.id, &c.chapter).await? {
        sqlx::query("DELETE FROM recommendations WHERE user_id = $1 AND article_id = $2").bind(user.id).bind(n(&row, "id")).execute(&st.db).await?;
    }
    Ok(json!({"ok": true}))
}

#[derive(Deserialize)]
struct SubrayarIn {
    text: String,
    #[serde(default)]
    note: String,
}

async fn subrayar(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    let id = p.param_i64("id")?;
    let b: SubrayarIn = p.json()?;
    let text: String = trunc(&b.text.split_whitespace().collect::<Vec<_>>().join(" "), 2000);
    if text.chars().count() < 3 {
        return Err(err(StatusCode::BAD_REQUEST, "El fragmento es demasiado corto"));
    }
    let note = trunc(&b.note, 500);
    let exists: Option<i64> = sqlx::query_scalar("SELECT id FROM articles WHERE id = $1").bind(id).fetch_optional(&st.db).await?;
    exists.ok_or_else(|| err(StatusCode::NOT_FOUND, "artículo no encontrado"))?;
    let hid: i64 = sqlx::query_scalar(
        "INSERT INTO highlights (user_id, article_id, text, note, source) VALUES ($1, $2, $3, $4, 'web')
         ON CONFLICT (user_id, article_id, text) DO UPDATE SET note = excluded.note RETURNING id",
    )
    .bind(user.id)
    .bind(id)
    .bind(&text)
    .bind(&note)
    .fetch_one(&st.db)
    .await?;
    Ok(json!({"id": hid, "text": text, "note": note, "name": user.display_name, "username": user.username}))
}

async fn borrar_subrayado(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    sqlx::query("DELETE FROM highlights WHERE id = $1 AND user_id = $2").bind(p.param_i64("id")?).bind(user.id).execute(&st.db).await?;
    Ok(json!({"ok": true}))
}

#[derive(Deserialize)]
struct SubrayadoIn {
    chapter: String,
    text: String,
    #[serde(default)]
    note: String,
}
#[derive(Deserialize)]
struct SubrayadosIn {
    items: Vec<SubrayadoIn>,
}

async fn subrayados_kindle(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    let b: SubrayadosIn = p.json()?;
    let (mut saved, mut unmatched) = (0u64, Vec::<String>::new());
    for h in b.items.iter().take(500) {
        let Some(row) = consultas::article_by_title(&st.db, user.id, &h.chapter).await? else {
            if !unmatched.contains(&h.chapter) {
                unmatched.push(h.chapter.clone());
            }
            continue;
        };
        // Si ya existe y cambió la nota (se añadió o editó después), se actualiza.
        let r = sqlx::query(
            "INSERT INTO highlights (user_id, article_id, text, note, source) VALUES ($1, $2, $3, $4, 'kindle')
             ON CONFLICT (user_id, article_id, text) DO UPDATE SET note = excluded.note WHERE highlights.note IS DISTINCT FROM excluded.note",
        )
        .bind(user.id)
        .bind(n(&row, "id"))
        .bind(trunc(&h.text, 2000))
        .bind(trunc(&h.note, 500))
        .execute(&st.db)
        .await?;
        saved += r.rows_affected();
    }
    unmatched.sort();
    Ok(json!({"guardados": saved, "sin_articulo": unmatched}))
}

/// Subrayados y notas del lector en Markdown, agrupados por artículo (plan de pago).
async fn exportar_subrayados(st: &Estado, p: Peticion) -> ApiResult<(Vec<u8>, String)> {
    let user = p.usuario()?;
    if !user.es_pro() {
        return Err(err(StatusCode::PAYMENT_REQUIRED, "Exportar subrayados es del plan de pago"));
    }
    let rows = sqlx::query(
        "SELECT a.id, a.title, a.link, a.author, f.title AS feed, h.text, h.note, h.created
         FROM highlights h JOIN articles a ON a.id = h.article_id JOIN feeds f ON f.id = a.feed_id
         WHERE h.user_id = $1 ORDER BY a.id, h.created",
    )
    .bind(user.id)
    .fetch_all(&st.db)
    .await?;
    let mut md = format!("# Subrayados de {}\n\n", user.display_name);
    let mut actual = -1;
    for r in &rows {
        if n(r, "id") != actual {
            actual = n(r, "id");
            md.push_str(&format!("\n## {}\n\n", txt(r, "title")));
            let (fuente, autor) = (txt(r, "feed"), txt(r, "author"));
            md.push_str(&format!("*{}{}*", fuente, if autor.is_empty() { String::new() } else { format!(", {autor}") }));
            let link = txt(r, "link");
            if !link.is_empty() {
                md.push_str(&format!(" — [original]({})", feeds::con_utm(&link, "exportacion")));
            }
            md.push_str("\n\n");
        }
        md.push_str(&format!("> {}\n", txt(r, "text").replace('\n', "\n> ")));
        let nota = txt(r, "note");
        if !nota.is_empty() {
            md.push_str(&format!("\nNota: {nota}\n"));
        }
        md.push('\n');
    }
    Ok((md.into_bytes(), format!("Gacetin-subrayados-{}.md", chrono::Local::now().format("%Y-%m-%d"))))
}

async fn actividad(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    let recs: Vec<Value> = consultas::friends_recommendations(&st.db, user.id, 30)
        .await?
        .into_iter()
        .map(|(i, username, at)| {
            json!({"name": i.recommended_by, "username": username, "title": i.title, "feed": i.feed_title,
                   "comment": i.comment.unwrap_or_default(), "when": at, "id": i.id})
        })
        .collect();
    let hls: Vec<Value> = consultas::friends_highlights(&st.db, user.id, 30)
        .await?
        .iter()
        .map(|h| {
            json!({"name": txt(h, "display_name"), "username": txt(h, "username"), "title": txt(h, "title"),
                   "text": txt(h, "text"), "note": txt(h, "note"), "when": txt(h, "created"), "id": n(h, "article_id")})
        })
        .collect();
    Ok(json!({"recs": recs, "hls": hls}))
}

// ---------- lectores ----------

async fn lectores(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    let rows = sqlx::query(
        "SELECT u.username, u.display_name, u.bio,
                EXISTS(SELECT 1 FROM follows WHERE follower_id = $1 AND followee_id = u.id)::int::int8 AS sigo,
                (SELECT COUNT(*) FROM recommendations WHERE user_id = u.id) AS recs,
                (SELECT COUNT(*) FROM follows WHERE followee_id = u.id) AS seguidores,
                (u.plan = 'pro' AND (u.plan_hasta IS NULL OR u.plan_hasta > ahora_txt()))::int::int8 AS pro
         FROM users u WHERE u.id != $1 ORDER BY sigo DESC, seguidores DESC, u.display_name",
    )
    .bind(user.id)
    .fetch_all(&st.db)
    .await?;
    // Sin distinguir mayúsculas ni tildes: «lucia» encuentra «Lucía»
    let terms: Vec<String> = sin_tildes(p.param("q").unwrap_or("")).split_whitespace().map(String::from).collect();
    let out: Vec<Value> = rows
        .iter()
        .filter(|r| coincide(&terms, &format!("{} {} {}", txt(r, "display_name"), txt(r, "username"), txt(r, "bio"))))
        .map(|r| {
            json!({"username": txt(r, "username"), "display_name": txt(r, "display_name"), "bio": txt(r, "bio"),
                   "sigo": n(r, "sigo") != 0, "recs": n(r, "recs"), "seguidores": n(r, "seguidores"),
                   "pro": nucleo::cobro_activo() && n(r, "pro") == 1})
        })
        .collect();
    match p.param("pagina").and_then(|v| v.parse::<usize>().ok()) {
        Some(pg) => {
            let (lectores, total, pagina, paginas) = paginar(out, pg);
            Ok(json!({"lectores": lectores, "total": total, "pagina": pagina, "paginas": paginas}))
        }
        None => Ok(Value::Array(out.into_iter().take(TOPE_KINDLE).collect())),
    }
}

async fn seguir(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    sqlx::query("INSERT INTO follows (follower_id, followee_id) SELECT $1, id FROM users WHERE username = $2 AND id != $1 ON CONFLICT DO NOTHING")
        .bind(user.id)
        .bind(p.param("username").unwrap_or_default())
        .execute(&st.db)
        .await?;
    Ok(json!({"ok": true}))
}

async fn dejar(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    sqlx::query("DELETE FROM follows WHERE follower_id = $1 AND followee_id = (SELECT id FROM users WHERE username = $2)")
        .bind(user.id)
        .bind(p.param("username").unwrap_or_default())
        .execute(&st.db)
        .await?;
    Ok(json!({"ok": true}))
}

async fn perfil(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    let u = p.param("username").unwrap_or_default();
    let fila = sqlx::query("SELECT u.id, u.username, u.display_name, u.bio, u.avatar_v, (u.plan = 'pro' AND (u.plan_hasta IS NULL OR u.plan_hasta > ahora_txt()))::int::int8 AS pro FROM users u WHERE u.username = $1")
        .bind(u)
        .fetch_optional(&st.db)
        .await?
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "lector no encontrado"))?;
    let pid = n(&fila, "id");
    let recs: Vec<Value> = sqlx::query(
        "SELECT a.id, a.title, f.title AS feed, r.comment, r.created FROM recommendations r
         JOIN articles a ON a.id = r.article_id JOIN feeds f ON f.id = a.feed_id WHERE r.user_id = $1 ORDER BY r.created DESC LIMIT 50",
    )
    .bind(pid)
    .fetch_all(&st.db)
    .await?
    .iter()
    .map(|r| json!({"id": n(r, "id"), "title": txt(r, "title"), "feed": s(r, "feed"), "comment": txt(r, "comment"), "when": txt(r, "created")}))
    .collect();
    let hls: Vec<Value> = sqlx::query(
        "SELECT a.id, a.title, h.text, h.note, h.created FROM highlights h JOIN articles a ON a.id = h.article_id
         WHERE h.user_id = $1 ORDER BY h.created DESC LIMIT 50",
    )
    .bind(pid)
    .fetch_all(&st.db)
    .await?
    .iter()
    .map(|r| json!({"id": n(r, "id"), "title": txt(r, "title"), "text": txt(r, "text"), "note": txt(r, "note"), "when": txt(r, "created")}))
    .collect();
    let lee: Vec<Value> = sqlx::query("SELECT f.id, f.title, f.site_url FROM subscriptions s JOIN feeds f ON f.id = s.feed_id WHERE s.user_id = $1 ORDER BY lower(f.title)")
        .bind(pid)
        .fetch_all(&st.db)
        .await?
        .iter()
        .map(|r| json!({"id": n(r, "id"), "title": s(r, "title"), "site_url": s(r, "site_url")}))
        .collect();
    let sigo: bool = sqlx::query_scalar("SELECT COUNT(*) > 0 FROM follows WHERE follower_id = $1 AND followee_id = $2")
        .bind(user.id)
        .bind(pid)
        .fetch_one(&st.db)
        .await?;
    let seguidores: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM follows WHERE followee_id = $1").bind(pid).fetch_one(&st.db).await?;
    let siguiendo: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM follows WHERE follower_id = $1").bind(pid).fetch_one(&st.db).await?;
    Ok(json!({
        "username": txt(&fila, "username"), "display_name": txt(&fila, "display_name"), "bio": txt(&fila, "bio"),
        "avatar": if n(&fila, "avatar_v") > 0 { Some(format!("/api/avatar/{}?v={}", txt(&fila, "username"), n(&fila, "avatar_v"))) } else { None },
        "pro": nucleo::cobro_activo() && n(&fila, "pro") == 1,
        "es_yo": pid == user.id, "sigo": sigo, "seguidores": seguidores, "siguiendo": siguiendo,
        "recs": recs, "hls": hls, "lee": lee,
    }))
}

#[derive(Deserialize)]
struct PerfilIn {
    display_name: String,
    #[serde(default)]
    bio: String,
}

async fn editar_perfil(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    let b: PerfilIn = p.json()?;
    let name = trunc(&b.display_name, 60);
    sqlx::query("UPDATE users SET display_name = $1, bio = $2 WHERE id = $3")
        .bind(if name.is_empty() { user.username.clone() } else { name })
        .bind(trunc(&b.bio, 280))
        .bind(user.id)
        .execute(&st.db)
        .await?;
    Ok(json!({"ok": true}))
}

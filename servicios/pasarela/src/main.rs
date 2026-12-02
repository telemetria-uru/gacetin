//! Pasarela HTTP/1.1 de Gacetín distribuido.
//!
//! Conserva exactamente las rutas `/api/*` de la versión de un solo nodo (la web y el plugin de KOReader no
//! cambian). Cada petición se autentica con `Lectores.Autenticar` y se traduce a una llamada gRPC del
//! servicio dueño de esa parte: lectores, fuentes, ediciones o imágenes.
use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, FromRequest, RawPathParams, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Redirect, Response},
    routing::{delete, get, post},
};
use nucleo::cliente::{self, con_reintentos};
use nucleo::rpc::{
    Archivo, Credencial, Peticion, Usuario, Vista, ediciones_client::EdicionesClient, fuentes_client::FuentesClient,
    imagenes_service_client::ImagenesServiceClient, lectores_client::LectoresClient,
};
use nucleo::{ApiError, err};
use serde_json::json;
use std::collections::HashMap;
use std::future::Future;
use std::time::{Duration, Instant};
use tonic::Status;
use tonic::transport::Channel;

const MB: usize = 1024 * 1024;

#[derive(Clone)]
struct Gw {
    lectores: LectoresClient<Channel>,
    fuentes: FuentesClient<Channel>,
    ediciones: EdicionesClient<Channel>,
    imagenes: ImagenesServiceClient<Channel>,
    secure_cookies: bool,
}

// ---------- contexto de cada petición ----------

/// Lo que la pasarela extrae de una petición HTTP para construir la llamada gRPC.
struct Ctx {
    peticion: Peticion,
    request_id: String,
    headers: HeaderMap,
    es_formulario: bool,
}

fn ip_cliente(headers: &HeaderMap) -> String {
    // Detrás de Cloudflare la IP real llega en CF-Connecting-IP; X-Forwarded-For es el respaldo.
    headers
        .get("cf-connecting-ip")
        .or_else(|| headers.get("x-forwarded-for"))
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(',').next())
        .map(|v| v.trim().to_string())
        .unwrap_or_else(|| "local".into())
}

fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    raw.split(';').find_map(|c| {
        let (k, v) = c.trim().split_once('=')?;
        (k == name).then(|| v.to_string())
    })
}

impl FromRequest<Gw> for Ctx {
    type Rejection = Response;

    async fn from_request(req: Request, st: &Gw) -> Result<Self, Self::Rejection> {
        let (mut parts, body) = req.into_parts();
        let mut parametros: HashMap<String, String> = HashMap::new();
        if let Some(q) = parts.uri.query() {
            parametros.extend(url::form_urlencoded::parse(q.as_bytes()).into_owned());
        }
        use axum::extract::FromRequestParts;
        if let Ok(ruta) = RawPathParams::from_request_parts(&mut parts, st).await {
            for (k, v) in ruta.iter() {
                parametros.insert(k.to_string(), v.to_string());
            }
        }
        let headers = parts.headers.clone();
        let request_id = parts.extensions.get::<IdPeticion>().map(|i| i.0.clone()).unwrap_or_default();
        let bytes = Bytes::from_request(Request::from_parts(parts, body), st).await.map_err(IntoResponse::into_response)?;
        let tipo = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("");
        let es_formulario = tipo.starts_with("application/x-www-form-urlencoded");
        let (cuerpo_json, binario) = if es_formulario {
            // formularios sin JavaScript (entrar/registro): sus campos van como parámetros
            parametros.extend(url::form_urlencoded::parse(&bytes).into_owned());
            (String::new(), Vec::new())
        } else if tipo.starts_with("application/json") || (!bytes.is_empty() && bytes[0] == b'{') {
            (String::from_utf8_lossy(&bytes).into_owned(), Vec::new())
        } else {
            (String::new(), bytes.to_vec())
        };
        Ok(Ctx {
            peticion: Peticion { usuario: None, parametros, cuerpo_json, binario, ip: ip_cliente(&headers) },
            request_id,
            headers,
            es_formulario,
        })
    }
}

impl Gw {
    /// Usuario por token (Kindle: «Authorization: Bearer …» o «?token=») o por la cookie de sesión (web).
    async fn usuario(&self, ctx: &Ctx) -> Result<Usuario, ApiError> {
        let bearer = ctx
            .headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .map(|t| t.trim().to_string());
        let token = bearer.or_else(|| ctx.peticion.parametros.get("token").cloned()).filter(|t| !t.is_empty());
        let credencial = match token {
            Some(token) => Credencial { token, sesion: String::new() },
            None => Credencial { token: String::new(), sesion: cookie(&ctx.headers, "sid").unwrap_or_default() },
        };
        if credencial.token.is_empty() && credencial.sesion.is_empty() {
            return Err(err(StatusCode::UNAUTHORIZED, "token inválido"));
        }
        let r = con_reintentos(true, || {
            let mut c = self.lectores.clone();
            let req = cliente::peticion(credencial.clone(), &ctx.request_id, Duration::from_secs(5));
            async move { c.autenticar(req).await }
        })
        .await?;
        Ok(r.into_inner())
    }
}

/// Plazo e idempotencia de cada tipo de llamada.
#[derive(Clone, Copy)]
struct Llamada {
    plazo: Duration,
    idempotente: bool,
}
const LECTURA: Llamada = Llamada { plazo: Duration::from_secs(10), idempotente: true };
const ESCRITURA: Llamada = Llamada { plazo: Duration::from_secs(10), idempotente: false };
const LENTA: Llamada = Llamada { plazo: Duration::from_secs(120), idempotente: true };
const LENTA_ESCRITURA: Llamada = Llamada { plazo: Duration::from_secs(120), idempotente: false };

/// Ejecuta una llamada gRPC con la petición del contexto (con o sin usuario) y sus reintentos.
async fn llamar<C, T, F, Fut>(gw: &Gw, cliente: &C, mut ctx: Ctx, autenticar: bool, tipo: Llamada, f: F) -> Result<T, ApiError>
where
    C: Clone,
    F: Fn(C, tonic::Request<Peticion>) -> Fut,
    Fut: Future<Output = Result<tonic::Response<T>, Status>>,
{
    if autenticar {
        ctx.peticion.usuario = Some(gw.usuario(&ctx).await?);
    }
    let r = con_reintentos(tipo.idempotente, || f(cliente.clone(), cliente::peticion(ctx.peticion.clone(), &ctx.request_id, tipo.plazo))).await?;
    Ok(r.into_inner())
}

fn json_vista(v: Vista) -> Response {
    ([(header::CONTENT_TYPE, "application/json")], v.json).into_response()
}

fn respuesta_archivo(a: Archivo) -> Response {
    let mut r = (StatusCode::OK, a.datos).into_response();
    let h = r.headers_mut();
    if let Ok(v) = HeaderValue::from_str(&a.tipo_mime) {
        h.insert(header::CONTENT_TYPE, v);
    }
    if !a.nombre.is_empty() {
        if let Ok(v) = HeaderValue::from_str(&format!("attachment; filename=\"{}\"", a.nombre)) {
            h.insert(header::CONTENT_DISPOSITION, v);
        }
    }
    if !a.cache_control.is_empty() {
        if let Ok(v) = HeaderValue::from_str(&a.cache_control) {
            h.insert(header::CACHE_CONTROL, v);
        }
    }
    r
}

fn error_http(e: ApiError) -> Response {
    (e.0, Json(json!({"detail": e.1}))).into_response()
}

/// Rutas que devuelven JSON: `vista!(servicio, método, autenticar, tipo)`.
macro_rules! vista {
    ($cliente:ident, $metodo:ident, $auth:expr, $tipo:expr) => {
        |State(gw): State<Gw>, ctx: Ctx| async move {
            match llamar(&gw, &gw.$cliente, ctx, $auth, $tipo, |mut c, r| async move { c.$metodo(r).await }).await {
                Ok(v) => json_vista(v),
                Err(e) => error_http(e),
            }
        }
    };
}

/// Rutas que devuelven un archivo (EPUB, PDF, Markdown, imagen).
macro_rules! archivo {
    ($cliente:ident, $metodo:ident, $auth:expr, $tipo:expr) => {
        |State(gw): State<Gw>, ctx: Ctx| async move {
            match llamar(&gw, &gw.$cliente, ctx, $auth, $tipo, |mut c, r| async move { c.$metodo(r).await }).await {
                Ok(a) => respuesta_archivo(a),
                Err(e) => error_http(e),
            }
        }
    };
}

fn router(gw: Gw) -> Router {
    Router::new()
        // ---- usados por el Kindle (no cambiar rutas ni formato) ----
        .route("/api/yo", get(vista!(lectores, yo, true, LECTURA)))
        .route("/api/edicion.epub", get(archivo!(ediciones, epub, true, LENTA)))
        .route("/api/edicion.pdf", get(archivo!(ediciones, pdf, true, LENTA)))
        .route("/api/subrayados", post(vista!(lectores, subrayados_kindle, true, ESCRITURA)))
        .route("/api/recomendar", post(vista!(lectores, recomendar_kindle, true, ESCRITURA)))
        .route("/api/no-recomendar", post(vista!(lectores, no_recomendar_kindle, true, ESCRITURA)))
        .route("/api/articulo", get(vista!(lectores, articulo_por_titulo, true, LECTURA)))
        .route("/api/actividad", get(vista!(lectores, actividad, true, LECTURA)))
        .route("/api/fuentes", get(vista!(fuentes, listar, true, LECTURA)).post(vista!(fuentes, anadir, true, LENTA_ESCRITURA)))
        .route("/api/fuentes/importar", post(vista!(fuentes, importar, true, LENTA_ESCRITURA)))
        .route("/api/fuentes/{id}/seguir", post(vista!(fuentes, seguir, true, ESCRITURA)))
        .route("/api/fuentes/{id}/quitar", post(vista!(fuentes, quitar, true, ESCRITURA)))
        .route("/api/fuentes/{id}/filtros", post(vista!(fuentes, filtros, true, ESCRITURA)))
        .route("/api/lectores", get(vista!(lectores, listar_lectores, true, LECTURA)))
        .route("/api/seguir/{username}", post(vista!(lectores, seguir, true, ESCRITURA)))
        .route("/api/dejar/{username}", post(vista!(lectores, dejar, true, ESCRITURA)))
        .route("/api/u/{username}", get(vista!(lectores, perfil, true, LECTURA)))
        .route("/api/perfil", post(vista!(lectores, editar_perfil, true, ESCRITURA)))
        .route("/api/perfil/foto", post(vista!(imagenes, subir_avatar, true, ESCRITURA)).delete(vista!(imagenes, borrar_avatar, true, ESCRITURA)))
        .route("/api/avatar/{username}", get(ver_avatar))
        // ---- web ----
        .route("/api/auth/registro", post(registro))
        .route("/api/auth/entrar", post(entrar))
        .route("/api/auth/salir", post(salir))
        .route("/api/portada", get(vista!(lectores, portada, true, LECTURA)))
        .route("/api/articulo/{id}", get(vista!(lectores, articulo, true, LECTURA)))
        .route("/api/articulo/{id}/recomendar", post(vista!(lectores, recomendar, true, ESCRITURA)))
        .route("/api/articulo/{id}/no-recomendar", post(vista!(lectores, no_recomendar, true, ESCRITURA)))
        .route("/api/articulo/{id}/subrayados", post(vista!(lectores, subrayar, true, ESCRITURA)))
        .route("/api/subrayado/{id}", delete(vista!(lectores, borrar_subrayado, true, ESCRITURA)))
        .route("/api/ajustes", post(vista!(lectores, ajustes, true, ESCRITURA)))
        .route("/api/subrayados/exportar", get(archivo!(lectores, exportar_subrayados, true, LECTURA)))
        .route("/api/kindle", get(vista!(lectores, kindle, true, LECTURA)))
        .route("/api/kindle/nuevo-token", post(vista!(lectores, nuevo_token, true, ESCRITURA)))
        // ---- plan, envíos y PDF por correo ----
        .route("/api/plan", get(vista!(lectores, plan, true, LECTURA)))
        .route("/api/plan/checkout", post(vista!(lectores, checkout, true, ESCRITURA)))
        .route("/api/plan/pago/{id}", get(vista!(lectores, ver_pago, true, LECTURA)))
        .route("/api/plan/pago/{id}/confirmar", post(vista!(lectores, confirmar_pago, true, ESCRITURA)))
        .route("/api/plan/cancelar", post(vista!(lectores, cancelar_plan, true, ESCRITURA)))
        .route("/api/envio", post(vista!(lectores, guardar_envio, true, ESCRITURA)))
        .route("/api/envio/probar", post(vista!(ediciones, probar_envio, true, LENTA_ESCRITURA)))
        .route("/api/pdf", post(vista!(lectores, guardar_pdf, true, ESCRITURA)))
        .route("/api/pdf/correo", post(vista!(lectores, pedir_codigo_pdf, true, ESCRITURA)))
        .route("/api/pdf/confirmar", post(vista!(lectores, confirmar_correo_pdf, true, ESCRITURA)))
        .route("/api/pdf/probar", post(vista!(ediciones, probar_pdf, true, LENTA_ESCRITURA)))
        .route("/api/salud", get(|| async { "ok" }))
        .route("/salud", get(salud))
        .with_state(gw)
        .merge(nucleo::fallos::rutas_admin())
        .layer(DefaultBodyLimit::max(6 * MB))
        .layer(middleware::from_fn(nucleo::fallos::middleware_http))
        .layer(middleware::from_fn(registro_peticiones))
}

// ---------- sesión ----------

impl Gw {
    fn cookie_sesion(&self, sid: &str) -> HeaderValue {
        let secure = if self.secure_cookies { "; Secure" } else { "" };
        HeaderValue::from_str(&format!("sid={sid}; Max-Age=31536000; Path=/; HttpOnly; SameSite=Lax{secure}")).unwrap()
    }
}

/// Registro y entrada aceptan formulario (la web sin JavaScript: responde con redirección) o JSON.
async fn sesion_nueva<F, Fut>(gw: Gw, mut ctx: Ctx, f: F) -> Response
where
    F: Fn(LectoresClient<Channel>, tonic::Request<Peticion>) -> Fut,
    Fut: Future<Output = Result<tonic::Response<Vista>, Status>>,
{
    let es_formulario = ctx.es_formulario;
    // en JSON los campos llegan en el cuerpo: se pasan como parámetros
    if !es_formulario {
        if let Ok(serde_json::Value::Object(m)) = serde_json::from_str::<serde_json::Value>(&ctx.peticion.cuerpo_json) {
            for (k, v) in m {
                ctx.peticion.parametros.insert(k, v.as_str().unwrap_or("").to_string());
            }
        }
    }
    let r = llamar(&gw, &gw.lectores, ctx, false, ESCRITURA, f).await;
    match r {
        Ok(v) => {
            let sid = serde_json::from_str::<serde_json::Value>(&v.json).ok().and_then(|j| j["sid"].as_str().map(String::from)).unwrap_or_default();
            let mut res = if es_formulario { Redirect::to("/").into_response() } else { Json(json!({"ok": true})).into_response() };
            res.headers_mut().insert(header::SET_COOKIE, gw.cookie_sesion(&sid));
            res
        }
        Err(e) if es_formulario => match e.2 {
            Some(codigo) => Redirect::to(&format!("/?error={codigo}")).into_response(),
            None => error_http(e),
        },
        Err(e) => error_http(ApiError(if e.2.is_some() { StatusCode::BAD_REQUEST } else { e.0 }, e.1, e.2)),
    }
}

async fn registro(State(gw): State<Gw>, ctx: Ctx) -> Response {
    sesion_nueva(gw, ctx, |mut c, r| async move { c.registrar(r).await }).await
}

async fn entrar(State(gw): State<Gw>, ctx: Ctx) -> Response {
    sesion_nueva(gw, ctx, |mut c, r| async move { c.entrar(r).await }).await
}

async fn salir(State(gw): State<Gw>, mut ctx: Ctx) -> Response {
    if let Some(sid) = cookie(&ctx.headers, "sid") {
        ctx.peticion.parametros.insert("sid".into(), sid);
        if let Err(e) = llamar(&gw, &gw.lectores, ctx, false, ESCRITURA, |mut c, r| async move { c.salir(r).await }).await {
            return error_http(e);
        }
    }
    let mut res = Redirect::to("/").into_response();
    res.headers_mut().insert(header::SET_COOKIE, HeaderValue::from_static("sid=; Max-Age=0; Path=/; HttpOnly; SameSite=Lax"));
    res
}

/// La foto de perfil es pública (sin sesión) y un 404 lleva caché corta.
async fn ver_avatar(State(gw): State<Gw>, ctx: Ctx) -> Response {
    match llamar(&gw, &gw.imagenes, ctx, false, LECTURA, |mut c, r| async move { c.ver_avatar(r).await }).await {
        Ok(a) => respuesta_archivo(a),
        Err(e) if e.0 == StatusCode::NOT_FOUND => (StatusCode::NOT_FOUND, [(header::CACHE_CONTROL, "public, max-age=300")]).into_response(),
        Err(e) => error_http(e),
    }
}

// ---------- salud y registro ----------

/// Estado de cada servicio según `grpc.health.v1` (lo consulta el orquestador o una persona).
async fn salud(State(gw): State<Gw>) -> Response {
    use tonic_health::pb::{HealthCheckRequest, health_client::HealthClient};
    let canales = [
        ("gacetin.Lectores", "LECTORES_URLS", "http://127.0.0.1:50051"),
        ("gacetin.Fuentes", "FUENTES_URLS", "http://127.0.0.1:50052"),
        ("gacetin.Ediciones", "EDICIONES_URLS", "http://127.0.0.1:50053"),
        ("gacetin.ImagenesService", "IMAGENES_URLS", "http://127.0.0.1:50054"),
    ];
    let _ = &gw;
    let mut servicios = serde_json::Map::new();
    let mut todo_ok = true;
    for (nombre, var, defecto) in canales {
        let mut c = HealthClient::new(CANALES_SALUD.get_or_init(Default::default).lock().unwrap().entry(var).or_insert_with(|| cliente::canal(var, defecto)).clone());
        let mut req = tonic::Request::new(HealthCheckRequest { service: nombre.into() });
        req.set_timeout(Duration::from_secs(2));
        let estado = match c.check(req).await {
            Ok(r) => format!("{:?}", r.into_inner().status()),
            Err(e) => format!("ERROR: {:?}", e.code()),
        };
        todo_ok &= estado == "Serving";
        servicios.insert(nombre.into(), estado.into());
    }
    let codigo = if todo_ok { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE };
    (codigo, Json(json!({"pasarela": "ok", "nodo": nucleo::nodo(), "servicios": servicios}))).into_response()
}

static CANALES_SALUD: std::sync::OnceLock<std::sync::Mutex<HashMap<&'static str, Channel>>> = std::sync::OnceLock::new();

#[derive(Clone)]
struct IdPeticion(String);

/// Asigna (o respeta) `x-request-id`, lo devuelve en la respuesta y registra método, ruta, estado y duración.
async fn registro_peticiones(mut req: Request, next: Next) -> Response<Body> {
    let id = req
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .filter(|v| !v.is_empty() && v.len() <= 64)
        .map(String::from)
        .unwrap_or_else(|| format!("{:016x}", rand::random::<u64>()));
    req.extensions_mut().insert(IdPeticion(id.clone()));
    let (metodo, ruta) = (req.method().clone(), req.uri().path().to_string());
    let inicio = Instant::now();
    let mut res = next.run(req).await;
    let ms = inicio.elapsed().as_millis() as u64;
    tracing::info!(request_id = %id, %metodo, ruta, estado = res.status().as_u16(), ms, "petición");
    if let Ok(v) = HeaderValue::from_str(&id) {
        res.headers_mut().insert("x-request-id", v);
    }
    res
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    nucleo::servidor::iniciar_logs("pasarela");
    let gw = Gw {
        lectores: LectoresClient::new(cliente::canal("LECTORES_URLS", "http://127.0.0.1:50051")),
        fuentes: FuentesClient::new(cliente::canal("FUENTES_URLS", "http://127.0.0.1:50052")),
        ediciones: EdicionesClient::new(cliente::canal("EDICIONES_URLS", "http://127.0.0.1:50053")).max_decoding_message_size(64 * MB),
        imagenes: ImagenesServiceClient::new(cliente::canal("IMAGENES_URLS", "http://127.0.0.1:50054")).max_encoding_message_size(8 * MB),
        secure_cookies: std::env::var("GACETIN_SECURE_COOKIES").as_deref() == Ok("1"),
    };
    let addr = std::env::var("GACETIN_ADDR").unwrap_or_else(|_| "0.0.0.0:8080".into());
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!(%addr, "pasarela HTTP/1.1 escuchando");
    axum::serve(listener, router(gw).into_make_service()).with_graceful_shutdown(nucleo::servidor::senal_apagado()).await?;
    Ok(())
}

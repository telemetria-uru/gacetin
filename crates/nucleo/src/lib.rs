//! Núcleo compartido de Gacetín distribuido: modelo, base de datos, contrato gRPC, generación de ediciones,
//! inyección de fallos y arranque común de los servicios.
pub mod clean;
pub mod cliente;
pub mod consultas;
pub mod correo;
pub mod db;
pub mod epub;
pub mod fallos;
pub mod feeds;
pub mod images;
pub mod pdf;
pub mod portada;
pub mod red;
pub mod servidor;
pub mod temas;

/// Código generado a partir de `proto/gacetin.proto`.
pub mod rpc {
    tonic::include_proto!("gacetin");
}

use axum::http::StatusCode;
use serde::de::DeserializeOwned;
use serde_json::Value;
use sqlx::PgPool;
use std::path::PathBuf;
use tonic::{Code, Status};

/// Estado de un servicio: conexión a la base, cliente HTTP y datos del nodo donde corre.
#[derive(Clone)]
pub struct Estado {
    pub db: PgPool,
    pub http: reqwest::Client,
    pub img_dir: PathBuf,
    /// Nombre del nodo (variable NODO) para logs y reparto de trabajo
    pub nodo: String,
}

impl Estado {
    pub async fn desde_entorno() -> anyhow::Result<Self> {
        let url = std::env::var("DATABASE_URL").unwrap_or_else(|_| "postgres://gacetin:gacetin@localhost:55432/gacetin".into());
        Ok(Estado {
            db: db::connect(&url).await?,
            http: feeds::client(),
            img_dir: std::env::var("IMG_CACHE").map(PathBuf::from).unwrap_or_else(|_| "data/img-cache".into()),
            nodo: nodo(),
        })
    }
}

pub fn nodo() -> String {
    std::env::var("NODO").ok().filter(|n| !n.is_empty()).unwrap_or_else(|| {
        std::fs::read_to_string("/etc/hostname").map(|h| h.trim().to_string()).unwrap_or_else(|_| "local".into())
    })
}

/// Con el cobro apagado (`GACETIN_COBRO` distinto de 1) todas las funciones de pago quedan abiertas.
pub fn cobro_activo() -> bool {
    std::env::var("GACETIN_COBRO").as_deref() == Ok("1")
}

/// Error con el formato de la API: {"detail": "..."}. El tercer campo es un código corto para los
/// formularios sin JavaScript (la pasarela redirige a «/?error=código»).
#[derive(Debug)]
pub struct ApiError(pub StatusCode, pub String, pub Option<&'static str>);

pub type ApiResult<T> = Result<T, ApiError>;

pub fn err(code: StatusCode, msg: &str) -> ApiError {
    ApiError(code, msg.to_string(), None)
}

impl From<sqlx::Error> for ApiError {
    fn from(e: sqlx::Error) -> Self {
        tracing::error!("base de datos: {e}");
        ApiError(StatusCode::INTERNAL_SERVER_ERROR, "Error interno".into(), None)
    }
}

impl From<anyhow::Error> for ApiError {
    fn from(e: anyhow::Error) -> Self {
        tracing::error!("{e:#}");
        ApiError(StatusCode::INTERNAL_SERVER_ERROR, "Error interno".into(), None)
    }
}

impl From<Status> for ApiError {
    /// Un error de otro servicio conserva su código HTTP original (viaja en los metadatos).
    fn from(s: Status) -> Self {
        let http = s
            .metadata()
            .get("x-http-status")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u16>().ok())
            .and_then(|v| StatusCode::from_u16(v).ok())
            .unwrap_or_else(|| http_de_grpc(s.code()));
        let codigo = s.metadata().get("x-gacetin-codigo").and_then(|v| v.to_str().ok()).and_then(codigo_estatico);
        let msg = if s.metadata().get("x-http-status").is_some() { s.message().to_string() } else { mensaje_transporte(s.code()) };
        ApiError(http, msg, codigo)
    }
}

impl From<ApiError> for Status {
    fn from(e: ApiError) -> Self {
        let mut s = Status::new(grpc_de_http(e.0), e.1);
        if let Ok(v) = e.0.as_u16().to_string().parse() {
            s.metadata_mut().insert("x-http-status", v);
        }
        if let Some(c) = e.2.and_then(|c| c.parse().ok()) {
            s.metadata_mut().insert("x-gacetin-codigo", c);
        }
        s
    }
}

fn codigo_estatico(c: &str) -> Option<&'static str> {
    ["demasiados", "cerrado", "registro", "existe", "login"].into_iter().find(|x| *x == c)
}

/// Correspondencia entre códigos HTTP y estados gRPC (la misma que recomienda gRPC para pasarelas).
pub fn grpc_de_http(c: StatusCode) -> Code {
    match c.as_u16() {
        400 => Code::InvalidArgument,
        401 => Code::Unauthenticated,
        402 => Code::FailedPrecondition,
        403 => Code::PermissionDenied,
        404 => Code::NotFound,
        409 => Code::AlreadyExists,
        429 => Code::ResourceExhausted,
        502 | 503 => Code::Unavailable,
        504 => Code::DeadlineExceeded,
        _ => Code::Internal,
    }
}

pub fn http_de_grpc(c: Code) -> StatusCode {
    match c {
        Code::Ok => StatusCode::OK,
        Code::InvalidArgument | Code::OutOfRange => StatusCode::BAD_REQUEST,
        Code::Unauthenticated => StatusCode::UNAUTHORIZED,
        Code::PermissionDenied => StatusCode::FORBIDDEN,
        Code::NotFound => StatusCode::NOT_FOUND,
        Code::AlreadyExists | Code::Aborted => StatusCode::CONFLICT,
        Code::ResourceExhausted => StatusCode::TOO_MANY_REQUESTS,
        Code::FailedPrecondition => StatusCode::PRECONDITION_FAILED,
        Code::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
        Code::DeadlineExceeded => StatusCode::GATEWAY_TIMEOUT,
        Code::Unimplemented => StatusCode::NOT_IMPLEMENTED,
        _ => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

fn mensaje_transporte(c: Code) -> String {
    match c {
        Code::Unavailable => "Servicio no disponible. Prueba de nuevo en unos segundos".into(),
        Code::DeadlineExceeded => "El servicio tardó demasiado en responder".into(),
        _ => "Error interno".into(),
    }
}

/// Lector autenticado (mismo modelo que la versión de un solo nodo).
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct User {
    pub id: i64,
    pub username: String,
    pub display_name: String,
    pub token: String,
    pub bio: Option<String>,
    pub tema: Option<String>,
    pub idioma: Option<String>,
    /// 1 si el plan de pago está vigente.
    pub pro: Option<i64>,
}

impl User {
    pub fn es_pro(&self) -> bool {
        !cobro_activo() || self.pro == Some(1)
    }
    /// Los temas son gratis: vale el que haya elegido, tenga el plan que tenga.
    pub fn tema(&self) -> &str {
        self.tema.as_deref().filter(|t| epub::TEMAS.contains(t)).unwrap_or("clasico")
    }
    pub fn idioma(&self) -> &str {
        self.idioma.as_deref().filter(|i| epub::IDIOMAS.contains(i)).unwrap_or("es")
    }
}

impl From<rpc::Usuario> for User {
    fn from(u: rpc::Usuario) -> Self {
        User {
            id: u.id,
            username: u.username,
            display_name: u.display_name,
            token: u.token,
            bio: Some(u.bio),
            tema: Some(u.tema),
            idioma: Some(u.idioma),
            pro: Some(u.pro as i64),
        }
    }
}

impl From<&User> for rpc::Usuario {
    fn from(u: &User) -> Self {
        rpc::Usuario {
            id: u.id,
            username: u.username.clone(),
            display_name: u.display_name.clone(),
            token: u.token.clone(),
            bio: u.bio.clone().unwrap_or_default(),
            tema: u.tema.clone().unwrap_or_default(),
            idioma: u.idioma.clone().unwrap_or_default(),
            pro: u.pro == Some(1),
        }
    }
}

/// Columnas del usuario con el plan calculado en el momento.
pub const USER_COLS: &str =
    "id, username, display_name, token, bio, tema, idioma, (plan = 'pro' AND (plan_hasta IS NULL OR plan_hasta > ahora_txt()))::int::int8 AS pro";

/// Lectura cómoda de una petición gRPC.
pub trait PeticionExt {
    fn usuario(&self) -> ApiResult<User>;
    fn param(&self, k: &str) -> Option<&str>;
    fn param_i64(&self, k: &str) -> ApiResult<i64>;
    fn json<T: DeserializeOwned>(&self) -> ApiResult<T>;
}

impl PeticionExt for rpc::Peticion {
    fn usuario(&self) -> ApiResult<User> {
        self.usuario.clone().map(User::from).ok_or_else(|| err(StatusCode::UNAUTHORIZED, "token inválido"))
    }
    fn param(&self, k: &str) -> Option<&str> {
        self.parametros.get(k).map(String::as_str)
    }
    fn param_i64(&self, k: &str) -> ApiResult<i64> {
        self.param(k).and_then(|v| v.parse().ok()).ok_or_else(|| err(StatusCode::BAD_REQUEST, &format!("parámetro {k} inválido")))
    }
    fn json<T: DeserializeOwned>(&self) -> ApiResult<T> {
        let txt = if self.cuerpo_json.trim().is_empty() { "{}" } else { &self.cuerpo_json };
        serde_json::from_str(txt).map_err(|e| err(StatusCode::UNPROCESSABLE_ENTITY, &format!("cuerpo inválido: {e}")))
    }
}

/// Respuesta JSON de un servicio.
pub fn vista(v: Value) -> Result<tonic::Response<rpc::Vista>, Status> {
    Ok(tonic::Response::new(rpc::Vista { json: v.to_string() }))
}

pub fn archivo(datos: Vec<u8>, tipo_mime: &str, nombre: &str) -> Result<tonic::Response<rpc::Archivo>, Status> {
    Ok(tonic::Response::new(rpc::Archivo { datos, tipo_mime: tipo_mime.into(), nombre: nombre.into(), cache_control: String::new() }))
}

/// Recorta a `n` caracteres.
pub fn trunc(s: &str, n: usize) -> String {
    s.trim().chars().take(n).collect()
}

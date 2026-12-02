//! Inyección de fallos para las pruebas del laboratorio (PF-03 y PF-04 del trabajo de grado).
//!
//! Variables de entorno (también se cambian en caliente con `POST /admin/fallos`):
//! - `FALLO_HTTP_500`: fracción de peticiones HTTP que responden 500 (0.0–1.0), solo en la pasarela.
//! - `FALLO_GRPC`: fracción de llamadas gRPC que terminan con un estado distinto de OK.
//! - `FALLO_GRPC_CODIGO`: estado gRPC de esos fallos (`UNAVAILABLE`, `INTERNAL`, `DEADLINE_EXCEEDED`…).
//! - `FALLO_LATENCIA_MS`: latencia añadida a cada petición.
//!
//! Cada fallo inyectado se cuenta: así se comparan los totales con lo que registra el agente.
use axum::{
    Json, Router,
    body::Body,
    extract::Request,
    http::{HeaderMap, Response, StatusCode},
    middleware::Next,
    response::IntoResponse,
    routing::get,
};
use rand::Rng;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    future::Future,
    pin::Pin,
    sync::{
        LazyLock, RwLock,
        atomic::{AtomicU64, Ordering},
    },
    task::{Context, Poll},
    time::Duration,
};
use tonic::Code;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub http_500: f64,
    #[serde(default)]
    pub grpc: f64,
    #[serde(default = "codigo_defecto")]
    pub grpc_codigo: String,
    #[serde(default)]
    pub latencia_ms: u64,
}

fn codigo_defecto() -> String {
    "UNAVAILABLE".into()
}

fn env_f64(k: &str) -> f64 {
    std::env::var(k).ok().and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0).clamp(0.0, 1.0)
}

static CONFIG: LazyLock<RwLock<Config>> = LazyLock::new(|| {
    RwLock::new(Config {
        http_500: env_f64("FALLO_HTTP_500"),
        grpc: env_f64("FALLO_GRPC"),
        grpc_codigo: std::env::var("FALLO_GRPC_CODIGO").unwrap_or_else(|_| codigo_defecto()),
        latencia_ms: std::env::var("FALLO_LATENCIA_MS").ok().and_then(|v| v.parse().ok()).unwrap_or(0),
    })
});

/// Contadores desde que arrancó el proceso.
pub struct Contadores {
    pub peticiones_http: AtomicU64,
    pub peticiones_grpc: AtomicU64,
    pub inyectados_http_500: AtomicU64,
    pub inyectados_grpc: AtomicU64,
}

pub static CONTADORES: Contadores = Contadores {
    peticiones_http: AtomicU64::new(0),
    peticiones_grpc: AtomicU64::new(0),
    inyectados_http_500: AtomicU64::new(0),
    inyectados_grpc: AtomicU64::new(0),
};

pub fn config() -> Config {
    CONFIG.read().unwrap_or_else(|e| e.into_inner()).clone()
}

fn codigo(nombre: &str) -> Code {
    match nombre.to_ascii_uppercase().as_str() {
        "CANCELLED" => Code::Cancelled,
        "UNKNOWN" => Code::Unknown,
        "INVALID_ARGUMENT" => Code::InvalidArgument,
        "DEADLINE_EXCEEDED" => Code::DeadlineExceeded,
        "NOT_FOUND" => Code::NotFound,
        "ALREADY_EXISTS" => Code::AlreadyExists,
        "PERMISSION_DENIED" => Code::PermissionDenied,
        "RESOURCE_EXHAUSTED" => Code::ResourceExhausted,
        "FAILED_PRECONDITION" => Code::FailedPrecondition,
        "ABORTED" => Code::Aborted,
        "OUT_OF_RANGE" => Code::OutOfRange,
        "UNIMPLEMENTED" => Code::Unimplemented,
        "INTERNAL" => Code::Internal,
        "DATA_LOSS" => Code::DataLoss,
        "UNAUTHENTICATED" => Code::Unauthenticated,
        _ => Code::Unavailable,
    }
}

fn toca(probabilidad: f64) -> bool {
    probabilidad > 0.0 && rand::thread_rng().gen_bool(probabilidad.min(1.0))
}

/// Las sondas de salud nunca fallan a propósito: si no, el orquestador reiniciaría el servicio.
fn es_salud(ruta: &str) -> bool {
    ruta.starts_with("/grpc.health") || ruta == "/salud" || ruta == "/api/salud" || ruta.starts_with("/admin/")
}

// ---------- HTTP (pasarela) ----------

/// Middleware de Axum: latencia añadida y respuestas 500 inyectadas.
pub async fn middleware_http(req: Request, next: Next) -> Response<Body> {
    let ruta = req.uri().path().to_string();
    if es_salud(&ruta) {
        return next.run(req).await;
    }
    CONTADORES.peticiones_http.fetch_add(1, Ordering::Relaxed);
    let c = config();
    if c.latencia_ms > 0 {
        tokio::time::sleep(Duration::from_millis(c.latencia_ms)).await;
    }
    if toca(c.http_500) {
        CONTADORES.inyectados_http_500.fetch_add(1, Ordering::Relaxed);
        tracing::info!(ruta, "fallo HTTP 500 inyectado");
        let mut r = (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"detail": "Fallo inyectado (prueba de laboratorio)"}))).into_response();
        r.headers_mut().insert("x-fallo-inyectado", "http-500".parse().unwrap());
        return r;
    }
    next.run(req).await
}

// ---------- gRPC (servicios) ----------

/// Capa Tower para el servidor tonic: responde con un estado gRPC de error sin llegar al servicio.
#[derive(Clone, Default)]
pub struct CapaGrpc;

impl<S> tower::Layer<S> for CapaGrpc {
    type Service = ServicioFallos<S>;
    fn layer(&self, inner: S) -> Self::Service {
        ServicioFallos { inner }
    }
}

#[derive(Clone)]
pub struct ServicioFallos<S> {
    inner: S,
}

impl<S, B> tower::Service<http::Request<B>> for ServicioFallos<S>
where
    S: tower::Service<http::Request<B>, Response = http::Response<tonic::body::Body>> + Clone + Send + 'static,
    S::Future: Send + 'static,
    B: Send + 'static,
{
    type Response = S::Response;
    type Error = S::Error;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Self::Error>> + Send>>;

    fn poll_ready(&mut self, cx: &mut Context<'_>) -> Poll<Result<(), Self::Error>> {
        self.inner.poll_ready(cx)
    }

    fn call(&mut self, req: http::Request<B>) -> Self::Future {
        let ruta = req.uri().path().to_string();
        // patrón recomendado por tower: usar el servicio que ya estaba listo y dejar un clon en su lugar
        let clon = self.inner.clone();
        let mut inner = std::mem::replace(&mut self.inner, clon);
        Box::pin(async move {
            if es_salud(&ruta) {
                return inner.call(req).await;
            }
            CONTADORES.peticiones_grpc.fetch_add(1, Ordering::Relaxed);
            let c = config();
            if c.latencia_ms > 0 {
                tokio::time::sleep(Duration::from_millis(c.latencia_ms)).await;
            }
            if toca(c.grpc) {
                CONTADORES.inyectados_grpc.fetch_add(1, Ordering::Relaxed);
                let code = codigo(&c.grpc_codigo);
                tracing::info!(ruta, codigo = ?code, "fallo gRPC inyectado");
                let mut s = tonic::Status::new(code, "Fallo inyectado (prueba de laboratorio)");
                s.metadata_mut().insert("x-fallo-inyectado", "grpc".parse().unwrap());
                return Ok(s.into_http());
            }
            inner.call(req).await
        })
    }
}

// ---------- administración ----------

fn autorizado(h: &HeaderMap) -> bool {
    let Ok(token) = std::env::var("ADMIN_TOKEN") else { return false };
    !token.is_empty() && h.get("x-admin-token").and_then(|v| v.to_str().ok()) == Some(token.as_str())
}

fn estado_json() -> serde_json::Value {
    json!({
        "servicio": std::env::var("SERVICIO").unwrap_or_default(),
        "nodo": crate::nodo(),
        "config": config(),
        "contadores": {
            "peticiones_http": CONTADORES.peticiones_http.load(Ordering::Relaxed),
            "peticiones_grpc": CONTADORES.peticiones_grpc.load(Ordering::Relaxed),
            "inyectados_http_500": CONTADORES.inyectados_http_500.load(Ordering::Relaxed),
            "inyectados_grpc": CONTADORES.inyectados_grpc.load(Ordering::Relaxed),
        }
    })
}

/// `GET /admin/fallos` (estado y contadores), `POST /admin/fallos` (nueva configuración) y
/// `DELETE /admin/fallos/contadores` (contadores a cero antes de cada prueba).
/// Exige la cabecera `x-admin-token` con el valor de `ADMIN_TOKEN`; sin esa variable queda desactivado.
pub fn rutas_admin() -> Router {
    Router::new()
        .route(
            "/admin/fallos/contadores",
            axum::routing::delete(|h: HeaderMap| async move {
                if !autorizado(&h) {
                    return (StatusCode::UNAUTHORIZED, Json(json!({"detail": "x-admin-token inválido"})));
                }
                for c in [&CONTADORES.peticiones_http, &CONTADORES.peticiones_grpc, &CONTADORES.inyectados_http_500, &CONTADORES.inyectados_grpc] {
                    c.store(0, Ordering::Relaxed);
                }
                (StatusCode::OK, Json(estado_json()))
            }),
        )
        .route(
        "/admin/fallos",
        get(|h: HeaderMap| async move {
            if !autorizado(&h) {
                return (StatusCode::UNAUTHORIZED, Json(json!({"detail": "x-admin-token inválido"})));
            }
            (StatusCode::OK, Json(estado_json()))
        })
        .post(|h: HeaderMap, Json(c): Json<Config>| async move {
            if !autorizado(&h) {
                return (StatusCode::UNAUTHORIZED, Json(json!({"detail": "x-admin-token inválido"})));
            }
            let c = Config { http_500: c.http_500.clamp(0.0, 1.0), grpc: c.grpc.clamp(0.0, 1.0), ..c };
            tracing::info!(?c, "nueva configuración de fallos");
            *CONFIG.write().unwrap_or_else(|e| e.into_inner()) = c;
            (StatusCode::OK, Json(estado_json()))
        }),
    )
}

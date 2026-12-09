//! Arranque común de los servicios gRPC: logs, salud, inyección de fallos y apagado ordenado.
use crate::{Estado, fallos};
use axum::{Json, Router, extract::State, http::StatusCode, routing::get};
use serde_json::json;
use std::net::SocketAddr;
use std::time::Duration;
use tonic::service::Routes;
use tonic_health::ServingStatus;

/// Logs en texto o en JSON (`LOG_JSON=1`), con el servicio y el nodo en cada línea.
pub fn iniciar_logs(servicio: &str) {
    // SAFETY: se llama al principio de main, antes de crear hilos.
    unsafe { std::env::set_var("SERVICIO", servicio) };
    let filtro = std::env::var("RUST_LOG").unwrap_or_else(|_| "info,h2=warn,tower=warn,hyper=warn,sqlx=warn".into());
    let b = tracing_subscriber::fmt().with_env_filter(filtro);
    if std::env::var("LOG_JSON").as_deref() == Ok("1") {
        b.json().flatten_event(true).init();
    } else {
        b.init();
    }
    tracing::info!(servicio, nodo = %crate::nodo(), "arrancando");
}

/// Espera SIGTERM (docker stop) o Ctrl+C.
pub async fn senal_apagado() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! { _ = ctrl_c => {}, _ = term => {} }
    tracing::info!("apagando: se terminan las peticiones en curso");
}

fn direccion(var: &str, defecto: &str) -> SocketAddr {
    std::env::var(var).unwrap_or_else(|_| defecto.into()).parse().expect("dirección inválida")
}

/// Rutas HTTP auxiliares de cada servicio: `/salud` (comprueba la base) y `/admin/fallos`.
pub fn rutas_auxiliares(st: Estado) -> Router {
    Router::new()
        .route(
            "/salud",
            get(|State(st): State<Estado>| async move {
                let db = sqlx::query_scalar::<_, i32>("SELECT 1").fetch_one(&st.db).await.is_ok();
                let codigo = if db { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE };
                (codigo, Json(json!({"servicio": std::env::var("SERVICIO").unwrap_or_default(), "nodo": st.nodo, "db": db})))
            }),
        )
        .with_state(st)
        .merge(fallos::rutas_admin())
}

/// Sirve las rutas gRPC en `GRPC_ADDR` y las auxiliares HTTP en `HTTP_ADDR` hasta recibir la señal de apagado.
/// `nombres` son los servicios gRPC que se marcan como SERVING en `grpc.health.v1`.
pub async fn servir(st: Estado, rutas: Routes, nombres: &[&str], grpc_defecto: &str, http_defecto: &str) -> anyhow::Result<()> {
    let (reporter, salud) = tonic_health::server::health_reporter();
    for n in nombres {
        reporter.set_service_status(*n, ServingStatus::Serving).await;
    }
    // Si la base cae, el servicio se anuncia NOT_SERVING para que los balanceadores lo eviten.
    {
        let (st, reporter, nombres) = (st.clone(), reporter.clone(), nombres.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        tokio::spawn(async move {
            let mut antes = true;
            loop {
                tokio::time::sleep(Duration::from_secs(5)).await;
                let ok = sqlx::query_scalar::<_, i32>("SELECT 1").fetch_one(&st.db).await.is_ok();
                if ok != antes {
                    let estado = if ok { ServingStatus::Serving } else { ServingStatus::NotServing };
                    tracing::warn!(?estado, "cambio de salud (base de datos)");
                    for n in &nombres {
                        reporter.set_service_status(n.as_str(), estado).await;
                    }
                    antes = ok;
                }
            }
        });
    }
    let grpc_addr = direccion("GRPC_ADDR", grpc_defecto);
    let http_addr = direccion("HTTP_ADDR", http_defecto);
    let rutas = rutas.add_service(salud);
    let (avisar, _) = tokio::sync::broadcast::channel::<()>(1);
    let (mut fin_grpc, mut fin_http) = (avisar.subscribe(), avisar.subscribe());
    tokio::spawn(async move {
        senal_apagado().await;
        let _ = avisar.send(());
    });
    tracing::info!(%grpc_addr, %http_addr, "escuchando");
    let grpc = tonic::transport::Server::builder()
        .timeout(Duration::from_secs(120))
        .layer(fallos::CapaGrpc)
        .add_routes(rutas)
        .serve_with_shutdown(grpc_addr, async move {
            let _ = fin_grpc.recv().await;
        });
    let listener = tokio::net::TcpListener::bind(http_addr).await?;
    let http = axum::serve(listener, rutas_auxiliares(st)).with_graceful_shutdown(async move {
        let _ = fin_http.recv().await;
    });
    let (g, h) = tokio::join!(grpc, http);
    g?;
    h?;
    Ok(())
}

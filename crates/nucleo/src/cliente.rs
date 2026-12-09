//! Clientes gRPC entre servicios: balanceo entre réplicas, plazos (deadline) y reintentos.
use std::future::Future;
use std::time::Duration;
use tonic::transport::{Channel, Endpoint};
use tonic::{Code, Status};

/// Canal hacia un servicio. `var` contiene una o varias direcciones separadas por comas
/// (`LECTORES_URLS=http://nodo2:50051,http://nodo4:50051`); con varias, las llamadas se reparten entre ellas.
/// La conexión es perezosa: el servicio puede no estar listo todavía cuando arranca el cliente.
pub fn canal(var: &str, defecto: &str) -> Channel {
    let lista = std::env::var(var).unwrap_or_else(|_| defecto.into());
    let endpoints: Vec<Endpoint> = lista
        .split(',')
        .map(str::trim)
        .filter(|u| !u.is_empty())
        .map(|u| {
            Endpoint::from_shared(u.to_string())
                .unwrap_or_else(|e| panic!("{var}: dirección inválida {u}: {e}"))
                .connect_timeout(Duration::from_secs(2))
                .tcp_keepalive(Some(Duration::from_secs(30)))
                .http2_keep_alive_interval(Duration::from_secs(30))
                .keep_alive_timeout(Duration::from_secs(10))
        })
        .collect();
    tracing::info!(servicio = var, replicas = endpoints.len(), direcciones = %lista, "canal gRPC");
    match endpoints.len() {
        0 => panic!("{var} está vacío"),
        1 => endpoints.into_iter().next().unwrap().connect_lazy(),
        _ => Channel::balance_list(endpoints.into_iter()),
    }
}

/// Construye la petición con el identificador de la petición original y su plazo.
pub fn peticion<T>(msg: T, request_id: &str, plazo: Duration) -> tonic::Request<T> {
    let mut r = tonic::Request::new(msg);
    if let Ok(v) = request_id.parse() {
        r.metadata_mut().insert("x-request-id", v);
    }
    r.set_timeout(plazo);
    r
}

/// Reintentos ante fallos transitorios (`UNAVAILABLE`), solo para llamadas idempotentes.
/// Número de reintentos en `GRPC_REINTENTOS` (2 por defecto; 0 los desactiva, útil para medir fallos crudos).
pub async fn con_reintentos<T, F, Fut>(idempotente: bool, mut llamada: F) -> Result<T, Status>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, Status>>,
{
    let max: u32 = if idempotente { std::env::var("GRPC_REINTENTOS").ok().and_then(|v| v.parse().ok()).unwrap_or(2) } else { 0 };
    let mut espera = Duration::from_millis(100);
    let mut intento = 0;
    loop {
        match llamada().await {
            Err(s) if s.code() == Code::Unavailable && intento < max => {
                intento += 1;
                tracing::warn!(intento, "servicio no disponible, se reintenta en {espera:?}: {}", s.message());
                tokio::time::sleep(espera).await;
                espera *= 3;
            }
            r => return r,
        }
    }
}

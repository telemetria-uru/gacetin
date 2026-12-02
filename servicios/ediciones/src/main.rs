//! Servicio de ediciones: compone el EPUB (Kindle/KOReader) y el PDF, y hace los envíos programados por correo.
//! Las imágenes se piden al servicio de imágenes por gRPC. Los envíos programados los hace una sola réplica
//! (la que tiene el candado consultivo de Postgres); si esa réplica cae, otra toma el relevo.
use axum::http::StatusCode;
use nucleo::cliente::{self, con_reintentos};
use nucleo::consultas;
use nucleo::images::FuenteImagenes;
use nucleo::rpc::{
    ediciones_server::{Ediciones, EdicionesServer},
    imagenes_service_client::ImagenesServiceClient,
    Archivo, PedidoImagenes, Peticion, Vista,
};
use nucleo::{correo, db, epub, err, pdf, vista, ApiResult, Estado, PeticionExt, User, USER_COLS};
use serde_json::json;
use sqlx::Row;
use std::collections::HashMap;
use std::time::Duration;
use tonic::transport::Channel;
use tonic::{Request, Response, Status};

#[derive(Clone)]
struct Servicio {
    st: Estado,
    imagenes: ImagenesServiceClient<Channel>,
}

/// Imágenes a través del servicio de imágenes. Si no responde, la edición sale sin fotos (no se cae entera).
struct Remotas<'a> {
    cliente: ImagenesServiceClient<Channel>,
    request_id: &'a str,
}

impl FuenteImagenes for Remotas<'_> {
    fn obtener<'a>(&'a self, urls: Vec<String>, color: bool) -> futures::future::BoxFuture<'a, HashMap<String, Vec<u8>>> {
        Box::pin(async move {
            if urls.is_empty() {
                return HashMap::new();
            }
            let r = con_reintentos(true, || {
                let mut c = self.cliente.clone();
                let pedido = PedidoImagenes { urls: urls.clone(), color };
                async move { c.obtener(cliente::peticion(pedido, self.request_id, Duration::from_secs(60))).await }
            })
            .await;
            match r {
                Ok(r) => r.into_inner().imagenes.into_iter().map(|i| (i.url, i.datos)).collect(),
                Err(e) => {
                    tracing::warn!("servicio de imágenes: {} ({:?}); la edición sale sin fotos", e.message(), e.code());
                    HashMap::new()
                }
            }
        })
    }
}

impl Servicio {
    async fn generar(&self, user: &User, tipo: &str, dias: Option<i64>, en_pdf: bool, request_id: &str) -> ApiResult<Vec<u8>> {
        let d = consultas::datos_edicion(&self.st.db, user, tipo, dias).await?;
        let imagenes = Remotas { cliente: self.imagenes.clone(), request_id };
        let datos = if en_pdf {
            pdf::build(&imagenes, &user.display_name, &d.articles, &d.friends, &d.social, tipo, user.tema(), user.idioma()).await?
        } else {
            epub::build(&imagenes, &user.display_name, &d.articles, &d.friends, &d.social, tipo, user.tema(), user.idioma()).await?
        };
        Ok(datos)
    }

    /// Genera la edición y la manda como adjunto.
    async fn enviar(&self, user: &User, destino: &str, tipo: &str, en_pdf: bool) -> anyhow::Result<()> {
        let rid = format!("envio-{}", uuid_corto());
        let datos = self.generar(user, tipo, None, en_pdf, &rid).await.map_err(|e| anyhow::anyhow!("{}", e.1))?;
        let hoy = chrono::Local::now().format("%Y-%m-%d").to_string();
        let (extension, mime) = if en_pdf { ("pdf", "application/pdf") } else { ("epub", "application/epub+zip") };
        correo::mandar(destino, &format!("Gacetín {hoy}"), "Tu edición de Gacetín.".into(), Some((format!("Gacetin-{hoy}.{extension}"), mime, datos))).await
    }
}

fn uuid_corto() -> String {
    format!("{:08x}", rand::random::<u32>())
}

fn request_id<T>(r: &Request<T>) -> String {
    r.metadata().get("x-request-id").and_then(|v| v.to_str().ok()).unwrap_or("").to_string()
}

fn tipo_y_dias(p: &Peticion) -> (String, Option<i64>) {
    (p.param("tipo").unwrap_or("dia").to_string(), p.param("dias").and_then(|d| d.parse().ok()))
}

#[tonic::async_trait]
impl Ediciones for Servicio {
    async fn epub(&self, r: Request<Peticion>) -> Result<Response<Archivo>, Status> {
        let rid = request_id(&r);
        let p = r.into_inner();
        let user = p.usuario()?;
        let (tipo, dias) = tipo_y_dias(&p);
        let datos = self.generar(&user, &tipo, dias, false, &rid).await?;
        let sufijo = match tipo.as_str() {
            "semana" => "semana-",
            "mes" => "mes-",
            _ => "",
        };
        nucleo::archivo(datos, "application/epub+zip", &format!("Gacetin-{sufijo}{}.epub", chrono::Local::now().format("%Y-%m-%d")))
    }

    async fn pdf(&self, r: Request<Peticion>) -> Result<Response<Archivo>, Status> {
        let rid = request_id(&r);
        let p = r.into_inner();
        let user = p.usuario()?;
        if !user.es_pro() {
            return Err(err(StatusCode::PAYMENT_REQUIRED, "El PDF es del plan de pago").into());
        }
        if !db::permitir(&self.st.db, &format!("pdf:{}", user.id), 20, Duration::from_secs(3600)).await {
            return Err(err(StatusCode::TOO_MANY_REQUESTS, "Demasiadas descargas. Prueba más tarde").into());
        }
        let (tipo, dias) = tipo_y_dias(&p);
        let datos = self.generar(&user, &tipo, dias, true, &rid).await?;
        nucleo::archivo(datos, "application/pdf", &format!("Gacetin-{}.pdf", chrono::Local::now().format("%Y-%m-%d")))
    }

    async fn probar_envio(&self, r: Request<Peticion>) -> Result<Response<Vista>, Status> {
        let user = r.get_ref().usuario()?;
        if !user.es_pro() {
            return Err(err(StatusCode::PAYMENT_REQUIRED, "El envío automático es del plan de pago").into());
        }
        if !db::permitir(&self.st.db, &format!("envioprueba:{}", user.id), 1, Duration::from_secs(300)).await {
            return Err(err(StatusCode::TOO_MANY_REQUESTS, "Espera unos minutos antes de volver a probar").into());
        }
        let fila = sqlx::query("SELECT kindle_email, envio_tipo FROM users WHERE id = $1").bind(user.id).fetch_one(&self.st.db).await.map_err(nucleo::ApiError::from)?;
        let email = consultas::txt(&fila, "kindle_email");
        if email.is_empty() {
            return Err(err(StatusCode::BAD_REQUEST, "Guarda primero tu correo @kindle.com").into());
        }
        let tipo = Some(consultas::txt(&fila, "envio_tipo")).filter(|t| !t.is_empty()).unwrap_or_else(|| "dia".into());
        self.enviar(&user, &email, &tipo, false).await.map_err(|e| err(StatusCode::BAD_GATEWAY, &format!("No se pudo enviar: {e}")))?;
        vista(json!({"ok": true}))
    }

    async fn probar_pdf(&self, r: Request<Peticion>) -> Result<Response<Vista>, Status> {
        let user = r.get_ref().usuario()?;
        if !user.es_pro() {
            return Err(err(StatusCode::PAYMENT_REQUIRED, "El PDF por correo es del plan de pago").into());
        }
        let email: Option<String> = sqlx::query_scalar("SELECT pdf_email FROM users WHERE id = $1 AND pdf_verificado = 1")
            .bind(user.id)
            .fetch_optional(&self.st.db)
            .await
            .map_err(nucleo::ApiError::from)?;
        let email = email.filter(|e| !e.is_empty()).ok_or_else(|| err(StatusCode::BAD_REQUEST, "Confirma primero tu correo"))?;
        if !db::permitir(&self.st.db, &format!("pdfprueba:{}", user.id), 1, Duration::from_secs(300)).await {
            return Err(err(StatusCode::TOO_MANY_REQUESTS, "Espera unos minutos antes de volver a probar").into());
        }
        let tipo: Option<String> = sqlx::query_scalar("SELECT pdf_tipo FROM users WHERE id = $1").bind(user.id).fetch_one(&self.st.db).await.map_err(nucleo::ApiError::from)?;
        self.enviar(&user, &email, tipo.as_deref().unwrap_or("dia"), true).await.map_err(|e| {
            tracing::warn!("PDF de prueba: {e}");
            err(StatusCode::BAD_GATEWAY, "No se pudo generar o enviar el PDF")
        })?;
        vista(json!({"ok": true}))
    }
}

// ---------- envíos programados con elección de líder ----------

/// Candado consultivo que identifica al líder de los envíos.
const CANDADO_ENVIOS: i64 = 0x6761_6365_7469_6e02;

/// Intenta ser el líder cada 15 s. El candado vive en una conexión propia: si el proceso o el nodo cae,
/// Postgres cierra la conexión, libera el candado y otra réplica lo toma en la siguiente vuelta.
fn iniciar_envios(sv: Servicio) {
    if std::env::var("SMTP_HOST").map_or(true, |h| h.trim().is_empty()) {
        tracing::info!("Envíos automáticos desactivados (falta SMTP_HOST)");
        return;
    }
    tokio::spawn(async move {
        loop {
            match sv.st.db.acquire().await {
                Ok(mut conexion) => {
                    let lider: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)").bind(CANDADO_ENVIOS).fetch_one(&mut *conexion).await.unwrap_or(false);
                    if lider {
                        tracing::info!(nodo = %sv.st.nodo, "esta réplica es la líder de los envíos programados");
                        loop {
                            // la conexión del candado debe seguir viva; si se cae, se deja de ser líder
                            if sqlx::query("SELECT 1").execute(&mut *conexion).await.is_err() {
                                tracing::warn!("se perdió la conexión del candado: deja de ser líder");
                                break;
                            }
                            if let Err(e) = ronda(&sv).await {
                                tracing::warn!("ronda de envíos: {e}");
                            }
                            tokio::time::sleep(Duration::from_secs(60)).await;
                        }
                        // la conexión puede estar rota: no se devuelve al pool
                        conexion.detach();
                    }
                }
                Err(e) => tracing::warn!("envíos: sin conexión a la base ({e})"),
            }
            tokio::time::sleep(Duration::from_secs(15)).await;
        }
    });
}

/// Los dos envíos programados: columnas propias de cada canal y si adjunta PDF.
const CANALES: [(&str, bool); 2] = [
    (
        "SELECT id, kindle_email AS email, envio_tipo AS tipo FROM users WHERE envio_activo = 1 AND kindle_email != '' AND envio_hora <= $1 \
         AND (ultimo_envio IS NULL OR ultimo_envio != $2) \
         AND ($3 = 0 OR (plan = 'pro' AND (plan_hasta IS NULL OR plan_hasta > ahora_txt())))",
        false,
    ),
    (
        "SELECT id, pdf_email AS email, pdf_tipo AS tipo FROM users WHERE pdf_activo = 1 AND pdf_verificado = 1 AND pdf_hora <= $1 \
         AND (pdf_ultimo IS NULL OR pdf_ultimo != $2) \
         AND ($3 = 0 OR (plan = 'pro' AND (plan_hasta IS NULL OR plan_hasta > ahora_txt())))",
        true,
    ),
];

async fn ronda(sv: &Servicio) -> anyhow::Result<()> {
    use chrono::Datelike;
    let ahora = chrono::Local::now();
    let hoy = ahora.format("%Y-%m-%d").to_string();
    for (consulta, en_pdf) in CANALES {
        let filas = sqlx::query(consulta)
            .bind(ahora.format("%H").to_string().parse::<i64>().unwrap_or(0))
            .bind(&hoy)
            // con el cobro apagado todos los usuarios cuentan como Pro (igual que `User::es_pro`)
            .bind(nucleo::cobro_activo() as i64)
            .fetch_all(&sv.st.db)
            .await?;
        let (marcar, anotar) = if en_pdf {
            ("UPDATE users SET pdf_ultimo = $1 WHERE id = $2", "UPDATE users SET pdf_error = $1 WHERE id = $2")
        } else {
            ("UPDATE users SET ultimo_envio = $1 WHERE id = $2", "UPDATE users SET envio_error = $1 WHERE id = $2")
        };
        for f in filas {
            let (id, email, tipo): (i64, String, String) = (f.get("id"), f.get("email"), f.get("tipo"));
            let toca = match tipo.as_str() {
                "semana" => ahora.weekday() == chrono::Weekday::Mon,
                "mes" => ahora.day() == 1,
                _ => true,
            };
            // se marca antes de enviar para no repetir si algo falla a medias
            sqlx::query(marcar).bind(&hoy).bind(id).execute(&sv.st.db).await?;
            if !toca {
                continue;
            }
            let user = sqlx::query_as::<_, User>(&format!("SELECT {USER_COLS} FROM users WHERE id = $1")).bind(id).fetch_one(&sv.st.db).await?;
            let error = match sv.enviar(&user, &email, &tipo, en_pdf).await {
                Ok(()) => None,
                Err(e) => {
                    tracing::warn!("envío a usuario {id}: {e}");
                    Some(e.to_string())
                }
            };
            sqlx::query(anotar).bind(error).bind(id).execute(&sv.st.db).await?;
        }
    }
    Ok(())
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    nucleo::servidor::iniciar_logs("ediciones");
    let st = Estado::desde_entorno().await?;
    let imagenes = ImagenesServiceClient::new(cliente::canal("IMAGENES_URLS", "http://127.0.0.1:50054")).max_decoding_message_size(64 * 1024 * 1024);
    let sv = Servicio { st: st.clone(), imagenes };
    iniciar_envios(sv.clone());
    let rutas = tonic::service::Routes::new(EdicionesServer::new(sv).max_encoding_message_size(64 * 1024 * 1024));
    nucleo::servidor::servir(st, rutas, &["gacetin.Ediciones"], "0.0.0.0:50053", "0.0.0.0:9053").await
}

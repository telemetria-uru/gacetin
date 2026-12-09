//! Servicio de imágenes: descarga y prepara las fotos de los artículos para las ediciones (caché en disco
//! de cada nodo) y guarda las fotos de perfil en la base (así cualquier réplica las sirve).
use axum::http::StatusCode;
use nucleo::images::{FuenteImagenes, Local};
use nucleo::rpc::{
    imagenes_service_server::{ImagenesService, ImagenesServiceServer},
    Archivo, Imagen, Imagenes, PedidoImagenes, Peticion, Vista,
};
use nucleo::{err, vista, ApiResult, Estado, PeticionExt};
use serde_json::json;
use tonic::{Request, Response, Status};

#[derive(Clone)]
struct Servicio {
    st: Estado,
}

#[tonic::async_trait]
impl ImagenesService for Servicio {
    async fn obtener(&self, r: Request<PedidoImagenes>) -> Result<Response<Imagenes>, Status> {
        let p = r.into_inner();
        if p.urls.len() > 200 {
            return Err(Status::invalid_argument("como máximo 200 imágenes por llamada"));
        }
        let local = Local { http: &self.st.http, dir: &self.st.img_dir };
        let mapa = local.obtener(p.urls, p.color).await;
        Ok(Response::new(Imagenes { imagenes: mapa.into_iter().map(|(url, datos)| Imagen { url, datos }).collect() }))
    }

    async fn subir_avatar(&self, r: Request<Peticion>) -> Result<Response<Vista>, Status> {
        vista(subir(&self.st, r.into_inner()).await?)
    }

    async fn borrar_avatar(&self, r: Request<Peticion>) -> Result<Response<Vista>, Status> {
        let user = r.get_ref().usuario()?;
        sqlx::query("DELETE FROM avatares WHERE user_id = $1").bind(user.id).execute(&self.st.db).await.map_err(nucleo::ApiError::from)?;
        sqlx::query("UPDATE users SET avatar_v = 0 WHERE id = $1").bind(user.id).execute(&self.st.db).await.map_err(nucleo::ApiError::from)?;
        vista(json!({"ok": true}))
    }

    async fn ver_avatar(&self, r: Request<Peticion>) -> Result<Response<Archivo>, Status> {
        let p = r.into_inner();
        // Con ?v= la URL cambia en cada subida y se cachea para siempre; sin ?v= (listas de lectores) solo unos minutos
        let cache = if p.param("v").is_some() { "public, max-age=31536000, immutable" } else { "public, max-age=300" };
        let datos: Option<Vec<u8>> = sqlx::query_scalar(
            "SELECT a.datos FROM avatares a JOIN users u ON u.id = a.user_id WHERE u.username = $1 AND u.avatar_v > 0",
        )
        .bind(p.param("username").unwrap_or_default())
        .fetch_optional(&self.st.db)
        .await
        .map_err(nucleo::ApiError::from)?;
        let datos = datos.ok_or_else(|| Status::from(err(StatusCode::NOT_FOUND, "sin foto")))?;
        Ok(Response::new(Archivo { datos, tipo_mime: "image/jpeg".into(), nombre: String::new(), cache_control: cache.into() }))
    }
}

/// Recibe la imagen en bruto (el navegador ya la recorta), la normaliza a 256×256 JPEG y la guarda.
async fn subir(st: &Estado, p: Peticion) -> ApiResult<serde_json::Value> {
    let user = p.usuario()?;
    let body = p.binario;
    if body.is_empty() || body.len() > 5 * 1024 * 1024 {
        return Err(err(StatusCode::BAD_REQUEST, "La imagen debe pesar menos de 5 MB"));
    }
    let jpeg = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, String> {
        let img = image::load_from_memory(&body).map_err(|_| "No se reconoce el formato de la imagen".to_string())?;
        let img = img.resize_to_fill(256, 256, image::imageops::FilterType::Lanczos3).to_rgb8();
        let mut out = std::io::Cursor::new(Vec::new());
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85).encode_image(&img).map_err(|e| e.to_string())?;
        Ok(out.into_inner())
    })
    .await
    .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, &e.to_string()))?
    .map_err(|e| err(StatusCode::BAD_REQUEST, &e))?;
    let v = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(1);
    let mut tx = st.db.begin().await?;
    sqlx::query("INSERT INTO avatares (user_id, datos) VALUES ($1, $2) ON CONFLICT (user_id) DO UPDATE SET datos = excluded.datos")
        .bind(user.id)
        .bind(jpeg)
        .execute(&mut *tx)
        .await?;
    sqlx::query("UPDATE users SET avatar_v = $1 WHERE id = $2").bind(v).bind(user.id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(json!({"ok": true, "avatar": format!("/api/avatar/{}?v={v}", user.username)}))
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    nucleo::servidor::iniciar_logs("imagenes");
    let st = Estado::desde_entorno().await?;
    let rutas = tonic::service::Routes::new(ImagenesServiceServer::new(Servicio { st: st.clone() }).max_decoding_message_size(8 * 1024 * 1024).max_encoding_message_size(64 * 1024 * 1024));
    nucleo::servidor::servir(st, rutas, &["gacetin.ImagenesService"], "0.0.0.0:50054", "0.0.0.0:9054").await
}

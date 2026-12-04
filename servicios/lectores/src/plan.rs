//! Ajustes del envío al Kindle y confirmación del correo para el PDF.
//! Los envíos en sí los hace el servicio de ediciones.
use crate::R;
use axum::http::StatusCode;
use nucleo::rpc::Peticion;
use nucleo::{correo, db, err, ApiResult, Estado, PeticionExt};
use serde::Deserialize;
use serde_json::json;
use sqlx::Row;

pub async fn estado(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    let r = sqlx::query("SELECT kindle_email, envio_activo, envio_hora, envio_tipo, ultimo_envio, envio_error, edicion_amigos, edicion_ampliada, palabras_silenciadas, pdf_email, pdf_verificado, pdf_codigo, pdf_activo, pdf_hora, pdf_tipo, pdf_ultimo, pdf_error FROM users WHERE id = $1")
        .bind(user.id)
        .fetch_one(&st.db)
        .await?;
    let g = |c: &str| r.try_get::<Option<String>, _>(c).ok().flatten();
    Ok(json!({
        "edicion_ampliada": r.try_get::<Option<i64>, _>("edicion_ampliada").ok().flatten().unwrap_or(0) == 1,
        "palabras_silenciadas": g("palabras_silenciadas").unwrap_or_default(),
        "edicion_amigos": r.try_get::<Option<i64>, _>("edicion_amigos").ok().flatten().unwrap_or(1) == 1,
        "remitente": std::env::var("SMTP_FROM").unwrap_or_default(),
        "envio": {
            "email": g("kindle_email").unwrap_or_default(),
            "activo": r.try_get::<i64, _>("envio_activo").unwrap_or(0) == 1,
            "hora": r.try_get::<i64, _>("envio_hora").unwrap_or(6),
            "tipo": g("envio_tipo").unwrap_or_else(|| "dia".into()),
            "ultimo": g("ultimo_envio"),
            "error": g("envio_error"),
        },
        "pdf": {
            "email": g("pdf_email").unwrap_or_default(),
            "verificado": r.try_get::<i64, _>("pdf_verificado").unwrap_or(0) == 1,
            "pendiente": g("pdf_codigo").is_some(),
            "activo": r.try_get::<i64, _>("pdf_activo").unwrap_or(0) == 1,
            "hora": r.try_get::<i64, _>("pdf_hora").unwrap_or(6),
            "tipo": g("pdf_tipo").unwrap_or_else(|| "dia".into()),
            "ultimo": g("pdf_ultimo"),
            "error": g("pdf_error"),
        }
    }))
}

#[derive(Deserialize)]
struct EnvioIn {
    email: String,
    activo: bool,
    hora: i64,
    tipo: String,
}

pub async fn guardar_envio(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    let p: EnvioIn = p.json()?;
    let email = p.email.trim().to_lowercase();
    if !email.is_empty() && !correo::email_valido(&email) {
        return Err(err(StatusCode::BAD_REQUEST, "Correo de Kindle inválido"));
    }
    if !(0..=23).contains(&p.hora) || !["dia", "semana", "mes"].contains(&p.tipo.as_str()) {
        return Err(err(StatusCode::BAD_REQUEST, "Hora o tipo de edición inválidos"));
    }
    if p.activo && email.is_empty() {
        return Err(err(StatusCode::BAD_REQUEST, "Indica tu correo @kindle.com para activar el envío"));
    }
    sqlx::query("UPDATE users SET kindle_email = $1, envio_activo = $2, envio_hora = $3, envio_tipo = $4, envio_error = NULL WHERE id = $5")
        .bind(email)
        .bind(p.activo as i64)
        .bind(p.hora)
        .bind(p.tipo)
        .bind(user.id)
        .execute(&st.db)
        .await?;
    Ok(json!({"ok": true}))
}


// ---------- PDF por correo ----------

#[derive(Deserialize)]
struct CorreoIn {
    email: String,
}

/// Guarda la dirección y le manda un código: solo se envían ediciones a correos confirmados,
/// para que nadie pueda usar el servidor para escribir a terceros.
pub async fn pedir_codigo(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    let p: CorreoIn = p.json()?;
    let email = p.email.trim().to_lowercase();
    if !correo::email_valido(&email) {
        return Err(err(StatusCode::BAD_REQUEST, "Correo inválido"));
    }
    let hora = std::time::Duration::from_secs(3600);
    if !db::permitir(&st.db, &format!("pdfcod:{}", user.id), 5, hora).await || !db::permitir(&st.db, &format!("pdfdest:{email}"), 3, hora).await {
        return Err(err(StatusCode::TOO_MANY_REQUESTS, "Demasiados códigos pedidos. Prueba dentro de una hora"));
    }
    let codigo = format!("{:06}", rand::Rng::gen_range(&mut rand::thread_rng(), 0..1_000_000));
    sqlx::query("UPDATE users SET pdf_email = $1, pdf_verificado = 0, pdf_activo = 0, pdf_codigo = $2, pdf_codigo_expira = $3, pdf_intentos = 0, pdf_error = NULL WHERE id = $4")
        .bind(&email)
        .bind(&codigo)
        .bind(chrono::Utc::now().timestamp() + 900)
        .bind(user.id)
        .execute(&st.db)
        .await?;
    let texto = format!("Tu código para recibir Gacetín en este correo es {codigo}. Caduca en 15 minutos. Si no lo pediste, ignora este mensaje.");
    correo::mandar(&email, "Gacetín: confirma tu correo", texto, None).await.map_err(|e| {
        tracing::warn!("código de PDF: {e}");
        err(StatusCode::BAD_GATEWAY, "No se pudo enviar el correo con el código")
    })?;
    Ok(json!({"ok": true}))
}

#[derive(Deserialize)]
struct CodigoIn {
    codigo: String,
}

pub async fn confirmar_correo(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    let p: CodigoIn = p.json()?;
    let r = sqlx::query("SELECT pdf_codigo, pdf_codigo_expira, pdf_intentos FROM users WHERE id = $1").bind(user.id).fetch_one(&st.db).await?;
    let codigo: Option<String> = r.get("pdf_codigo");
    let vigente = r.get::<i64, _>("pdf_codigo_expira") >= chrono::Utc::now().timestamp() && r.get::<i64, _>("pdf_intentos") < 5;
    let Some(codigo) = codigo.filter(|_| vigente) else {
        return Err(err(StatusCode::BAD_REQUEST, "El código caducó. Pide uno nuevo"));
    };
    if p.codigo.trim() != codigo {
        sqlx::query("UPDATE users SET pdf_intentos = pdf_intentos + 1 WHERE id = $1").bind(user.id).execute(&st.db).await?;
        return Err(err(StatusCode::BAD_REQUEST, "Código incorrecto"));
    }
    sqlx::query("UPDATE users SET pdf_verificado = 1, pdf_codigo = NULL WHERE id = $1").bind(user.id).execute(&st.db).await?;
    Ok(json!({"ok": true}))
}

#[derive(Deserialize)]
struct PdfIn {
    activo: bool,
    hora: i64,
    tipo: String,
}

pub async fn correo_confirmado(st: &Estado, uid: i64) -> ApiResult<String> {
    let email: Option<String> = sqlx::query_scalar("SELECT pdf_email FROM users WHERE id = $1 AND pdf_verificado = 1").bind(uid).fetch_optional(&st.db).await?;
    email.filter(|e| !e.is_empty()).ok_or_else(|| err(StatusCode::BAD_REQUEST, "Confirma primero tu correo"))
}

pub async fn guardar_pdf(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    let p: PdfIn = p.json()?;
    if !(0..=23).contains(&p.hora) || !["dia", "semana", "mes"].contains(&p.tipo.as_str()) {
        return Err(err(StatusCode::BAD_REQUEST, "Hora o tipo de edición inválidos"));
    }
    if p.activo {
        correo_confirmado(&st, user.id).await?;
    }
    sqlx::query("UPDATE users SET pdf_activo = $1, pdf_hora = $2, pdf_tipo = $3, pdf_error = NULL WHERE id = $4")
        .bind(p.activo as i64)
        .bind(p.hora)
        .bind(p.tipo)
        .bind(user.id)
        .execute(&st.db)
        .await?;
    Ok(json!({"ok": true}))
}


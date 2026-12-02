//! Plan de pago (pasarela SIMULADA, solo con `GACETIN_PASARELA_SIMULADA=1`), ajustes del envío al Kindle
//! y confirmación del correo para el PDF. Los envíos en sí los hace el servicio de ediciones.
use crate::R;
use axum::http::StatusCode;
use nucleo::rpc::Peticion;
use nucleo::{correo, db, err, ApiResult, Estado, PeticionExt, User};
use serde::Deserialize;
use serde_json::json;
use sqlx::Row;

fn pasarela_simulada() -> bool {
    std::env::var("GACETIN_PASARELA_SIMULADA").as_deref() == Ok("1")
}

/// Precio en centavos de dólar y duración en días de cada periodo.
fn periodo(p: &str) -> (i64, i64) {
    let env = |k: &str, defecto: i64| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(defecto);
    match p {
        "anual" => (env("PRECIO_ANUAL_CENTAVOS", 1000), 365),
        _ => (env("PRECIO_MENSUAL_CENTAVOS", 100), 30),
    }
}

fn dinero(centavos: i64) -> String {
    format!("{}.{:02} USD", centavos / 100, centavos % 100)
}


pub async fn estado(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    let r = sqlx::query("SELECT kindle_email, envio_activo, envio_hora, envio_tipo, ultimo_envio, envio_error, plan_hasta, edicion_amigos, edicion_ampliada, palabras_silenciadas, pdf_email, pdf_verificado, pdf_codigo, pdf_activo, pdf_hora, pdf_tipo, pdf_ultimo, pdf_error FROM users WHERE id = $1")
        .bind(user.id)
        .fetch_one(&st.db)
        .await?;
    let g = |c: &str| r.try_get::<Option<String>, _>(c).ok().flatten();
    let pagos = sqlx::query("SELECT periodo, monto_centavos, tarjeta_ultimos4, pagado FROM pagos WHERE user_id = $1 AND estado = 'pagado' ORDER BY pagado DESC LIMIT 5")
        .bind(user.id)
        .fetch_all(&st.db)
        .await?
        .iter()
        .map(|fila| {
            json!({
                "periodo": fila.get::<String, _>("periodo"),
                "monto": dinero(fila.get::<i64, _>("monto_centavos")),
                "tarjeta": fila.get::<Option<String>, _>("tarjeta_ultimos4"),
                "fecha": fila.get::<Option<String>, _>("pagado"),
            })
        })
        .collect::<Vec<_>>();
    Ok(json!({
        "cobro": nucleo::cobro_activo(),
        "pro": user.es_pro(),
        "plan_hasta": g("plan_hasta"),
        "pagos": pagos,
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

#[derive(Deserialize, Default)]
struct CheckoutIn {
    #[serde(default)]
    periodo: String,
}

/// Crea un pago pendiente y devuelve la dirección de la página de pago.
pub async fn checkout(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    let body: CheckoutIn = p.json().unwrap_or_default();
    if !nucleo::cobro_activo() || !pasarela_simulada() {
        return Err(err(StatusCode::SERVICE_UNAVAILABLE, "El cobro no está disponible"));
    }
    let per = if body.periodo == "anual" { "anual" } else { "mensual" };
    let (centavos, _) = periodo(per);
    let id = db::token_urlsafe(12);
    sqlx::query("INSERT INTO pagos (id, user_id, periodo, monto_centavos, estado) VALUES ($1, $2, $3, $4, 'pendiente')")
        .bind(&id)
        .bind(user.id)
        .bind(per)
        .bind(centavos)
        .execute(&st.db)
        .await?;
    Ok(json!({"url": format!("/pago/{id}")}))
}

pub async fn ver_pago(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    let id = p.param("id").unwrap_or_default().to_string();
    let fila = sqlx::query("SELECT periodo, monto_centavos, estado FROM pagos WHERE id = $1 AND user_id = $2")
        .bind(&id)
        .bind(user.id)
        .fetch_optional(&st.db)
        .await?
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "Pago no encontrado"))?;
    Ok(json!({
        "id": id,
        "periodo": fila.get::<String, _>("periodo"),
        "monto": dinero(fila.get::<i64, _>("monto_centavos")),
        "estado": fila.get::<String, _>("estado"),
    }))
}

#[derive(Deserialize)]
struct TarjetaIn {
    numero: String,
    vence: String,
    cvc: String,
}

/// Tarjetas de prueba de la pasarela simulada.
const TARJETA_OK: &str = "4242424242424242";
const TARJETA_RECHAZADA: &str = "4000000000000002";

pub async fn confirmar(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    let t: TarjetaIn = p.json()?;
    let id = p.param("id").unwrap_or_default().to_string();
    if !nucleo::cobro_activo() || !pasarela_simulada() {
        return Err(err(StatusCode::SERVICE_UNAVAILABLE, "El cobro no está disponible"));
    }
    if !db::permitir(&st.db, &format!("pago:{}", user.id), 20, std::time::Duration::from_secs(3600)).await {
        return Err(err(StatusCode::TOO_MANY_REQUESTS, "Demasiados intentos de pago. Prueba más tarde"));
    }
    let fila = sqlx::query("SELECT periodo, monto_centavos, estado FROM pagos WHERE id = $1 AND user_id = $2")
        .bind(&id)
        .bind(user.id)
        .fetch_optional(&st.db)
        .await?
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "Pago no encontrado"))?;
    if fila.get::<String, _>("estado") != "pendiente" {
        return Err(err(StatusCode::CONFLICT, "Este pago ya se procesó"));
    }
    // validación del formulario (la simulación no guarda nunca el número completo)
    let numero: String = t.numero.chars().filter(|c| !c.is_whitespace()).collect();
    let cvc_ok = (3..=4).contains(&t.cvc.len()) && t.cvc.chars().all(|c| c.is_ascii_digit());
    let vence_ok = t
        .vence
        .split_once('/')
        .and_then(|(m, a)| Some((m.trim().parse::<u32>().ok()?, a.trim().parse::<i32>().ok()?)))
        .map(|(m, a)| {
            let a = if a < 100 { 2000 + a } else { a };
            let hoy = chrono::Utc::now();
            use chrono::Datelike;
            (1..=12).contains(&m) && (a, m) >= (hoy.year(), hoy.month())
        })
        .unwrap_or(false);
    if !numero.chars().all(|c| c.is_ascii_digit()) || numero.len() != 16 || !cvc_ok || !vence_ok {
        return Err(err(StatusCode::BAD_REQUEST, "Revisa los datos de la tarjeta (16 dígitos, vencimiento MM/AA y CVC)"));
    }
    let ultimos4 = numero[12..].to_string();
    if numero == TARJETA_RECHAZADA {
        sqlx::query("UPDATE pagos SET estado = 'rechazado', tarjeta_ultimos4 = $1 WHERE id = $2").bind(&ultimos4).bind(&id).execute(&st.db).await?;
        return Err(err(StatusCode::PAYMENT_REQUIRED, "Tarjeta rechazada (simulación). Crea un pago nuevo para intentarlo otra vez"));
    }
    if numero != TARJETA_OK {
        return Err(err(StatusCode::BAD_REQUEST, "Pasarela de pruebas: usa la tarjeta 4242 4242 4242 4242"));
    }
    let per = fila.get::<String, _>("periodo");
    sqlx::query("UPDATE pagos SET estado = 'pagado', tarjeta_ultimos4 = $1, pagado = ahora_txt() WHERE id = $2").bind(&ultimos4).bind(&id).execute(&st.db).await?;
    activar_plan(&st, user.id, &per).await?;
    Ok(json!({"ok": true}))
}

/// Activa el plan Pro; si ya estaba activo, el nuevo periodo se suma al final del vigente.
async fn activar_plan(st: &Estado, uid: i64, per: &str) -> ApiResult<()> {
    let (_, dias) = periodo(per);
    let actual: Option<String> = sqlx::query_scalar("SELECT CASE WHEN plan = 'pro' AND plan_hasta > ahora_txt() THEN plan_hasta END FROM users WHERE id = $1")
        .bind(uid)
        .fetch_one(&st.db)
        .await?;
    let base = actual
        .and_then(|d| chrono::NaiveDateTime::parse_from_str(&d, "%Y-%m-%d %H:%M:%S").ok())
        .map(|d| d.and_utc())
        .unwrap_or_else(chrono::Utc::now);
    let hasta = (base + chrono::Duration::days(dias)).format("%Y-%m-%d %H:%M:%S").to_string();
    sqlx::query("UPDATE users SET plan = 'pro', plan_hasta = $1 WHERE id = $2").bind(hasta).bind(uid).execute(&st.db).await?;
    Ok(())
}

/// Cancela el plan al instante (en la simulación no hay reembolsos) y apaga el envío automático.
pub async fn cancelar(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    sqlx::query("UPDATE users SET plan = 'gratis', plan_hasta = NULL, envio_activo = 0, pdf_activo = 0 WHERE id = $1").bind(user.id).execute(&st.db).await?;
    Ok(json!({"ok": true}))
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
    if !user.es_pro() {
        return Err(err(StatusCode::PAYMENT_REQUIRED, "El envío automático es del plan de pago"));
    }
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

fn exigir_plan(user: &User) -> ApiResult<()> {
    if user.es_pro() { Ok(()) } else { Err(err(StatusCode::PAYMENT_REQUIRED, "El PDF por correo es del plan de pago")) }
}

#[derive(Deserialize)]
struct CorreoIn {
    email: String,
}

/// Guarda la dirección y le manda un código: solo se envían ediciones a correos confirmados,
/// para que nadie pueda usar el servidor para escribir a terceros.
pub async fn pedir_codigo(st: &Estado, p: Peticion) -> R {
    let user = p.usuario()?;
    let p: CorreoIn = p.json()?;
    exigir_plan(&user)?;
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
    exigir_plan(&user)?;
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
    exigir_plan(&user)?;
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


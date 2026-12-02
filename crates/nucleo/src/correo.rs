//! Correo saliente por SMTP (envíos al Kindle, PDF por correo y códigos de confirmación).

/// Manda un correo por el SMTP configurado, con adjunto opcional (nombre, tipo MIME, datos).
pub async fn mandar(destino: &str, asunto: &str, texto: String, adjunto: Option<(String, &str, Vec<u8>)>) -> anyhow::Result<()> {
    use lettre::{
        AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
        message::{Attachment, MultiPart, SinglePart, header::ContentType},
        transport::smtp::authentication::Credentials,
    };
    let host = std::env::var("SMTP_HOST").ok().filter(|h| !h.trim().is_empty()).ok_or_else(|| anyhow::anyhow!("el correo saliente no está configurado"))?;
    let usuario = std::env::var("SMTP_USER").unwrap_or_default();
    let clave = std::env::var("SMTP_PASS").unwrap_or_default();
    let desde = std::env::var("SMTP_FROM").ok().filter(|d| !d.trim().is_empty()).unwrap_or_else(|| usuario.clone());
    let puerto: u16 = std::env::var("SMTP_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(587);
    let mut cuerpo = MultiPart::mixed().singlepart(SinglePart::plain(texto));
    if let Some((nombre, mime, datos)) = adjunto {
        cuerpo = cuerpo.singlepart(Attachment::new(nombre).body(datos, ContentType::parse(mime)?));
    }
    let mail = Message::builder().from(desde.parse()?).to(destino.parse()?).subject(asunto).multipart(cuerpo)?;
    let mut t = if puerto == 465 { AsyncSmtpTransport::<Tokio1Executor>::relay(&host)? } else { AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&host)? }.port(puerto);
    if !usuario.is_empty() {
        t = t.credentials(Credentials::new(usuario, clave));
    }
    t.build().send(mail).await?;
    Ok(())
}


/// Validación sencilla de una dirección de correo.
pub fn email_valido(e: &str) -> bool {
    let e = e.trim();
    e.len() <= 120 && e.matches('@').count() == 1 && !e.starts_with('@') && !e.ends_with('@') && e.split('@').nth(1).map(|d| d.contains('.')).unwrap_or(false) && !e.contains(char::is_whitespace)
}

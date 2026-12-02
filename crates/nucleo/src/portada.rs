//! Portada de la edición EPUB: una imagen 3:4 con la cabecera del tema, la fecha y los titulares.
//! Es la miniatura que muestran KOReader y el Kindle en la biblioteca, y la primera página del libro.
//! La compone Typst (como el PDF) y se guarda en JPEG en grises, que es lo que pinta la tinta electrónica.
use crate::clean;
use crate::epub::{Item, TEMAS};
use crate::temas;
use chrono::Local;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

const PLANTILLA: &str = include_str!("../assets/portada/portada.typ");
const LOGO: &[u8] = include_bytes!("../assets/UnifrakturMaguntia-Book.ttf");
/// Una composición a la vez: el servidor tiene poca máquina.
static TURNO: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
/// 120 mm a 260 ppp ≈ 1228 × 1638 px: la pantalla de un Kindle Paperwhite.
const PPP: &str = "260";

struct Carpeta(PathBuf);
impl Drop for Carpeta {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Devuelve el JPEG de la portada. `fotos` son las imágenes ya descargadas para la edición
/// (url → bytes); se usa la del primer artículo que tenga una.
#[allow(clippy::too_many_arguments)]
pub async fn componer(
    display_name: &str,
    articles: &[Item],
    friends: &[Item],
    fotos: &HashMap<String, Vec<u8>>,
    tipo_ed: &str,
    tema: &str,
    idioma: &str,
) -> anyhow::Result<Vec<u8>> {
    let now = Local::now();
    let t = temas::textos(idioma);
    let nombre_tipo = match tipo_ed {
        "semana" => t.semanal,
        "mes" => t.mensual,
        _ => t.diaria,
    };
    let todos: Vec<&Item> = articles.iter().chain(friends).collect();

    let carpeta = Carpeta(std::env::temp_dir().join(format!("gacetin-portada-{}", uuid::Uuid::new_v4())));
    let dir = carpeta.0.as_path();
    tokio::fs::create_dir_all(dir.join("fonts")).await?;
    tokio::fs::write(dir.join("fonts/UnifrakturMaguntia-Book.ttf"), LOGO).await?;
    let (_, fuentes) = temas::estilo(tema);
    for (nombre, datos) in &fuentes {
        let datos: &[u8] = datos;
        tokio::fs::write(dir.join("fonts").join(nombre.to_string()), datos).await?;
    }

    // Foto de apertura: la del primer artículo que tenga una descargada
    let mut foto = Value::Null;
    if let Some(datos) = todos.iter().filter_map(|a| a.image.as_ref()).find_map(|u| fotos.get(u)) {
        tokio::fs::write(dir.join("foto.jpg"), datos).await?;
        foto = Value::String("foto.jpg".into());
    }

    // El primero lleva entradilla; luego hasta seis titulares más (la plantilla usa 3 con foto, 6 sin ella)
    let titulares: Vec<Value> = todos
        .iter()
        .take(7)
        .enumerate()
        .map(|(i, a)| {
            let resumen = a.summary.as_deref().filter(|s| !s.is_empty()).or(a.content.as_deref()).unwrap_or("");
            json!({
                "titulo": clean::text(&a.title, Some(if i == 0 { 110 } else { 80 })),
                "fuente": a.feed_title.clone().unwrap_or_default(),
                "entradilla": if i == 0 { clean::text(resumen, Some(170)) } else { String::new() },
            })
        })
        .collect();

    let datos = json!({
        "tema": if TEMAS.contains(&tema) { tema } else { "clasico" },
        "idioma": idioma,
        "lema": t.lema,
        "fecha": temas::fecha_larga(&now, idioma),
        "edicion": format!("{nombre_tipo} {} {display_name}", t.de),
        "total": format!("{} {}", todos.len(), t.articulos),
        "vacio": t.vacio,
        "foto": foto,
        "titulares": titulares,
    });
    tokio::fs::write(dir.join("datos.json"), serde_json::to_vec(&datos)?).await?;
    tokio::fs::write(dir.join("portada.typ"), PLANTILLA).await?;

    let _turno = TURNO.acquire().await?;
    let typst = std::env::var("GACETIN_TYPST").unwrap_or_else(|_| "typst".into());
    let orden = tokio::process::Command::new(typst)
        .arg("compile")
        .arg("--root")
        .arg(dir)
        .arg("--font-path")
        .arg(dir.join("fonts"))
        .arg("--format")
        .arg("png")
        .arg("--ppi")
        .arg(PPP)
        .arg(dir.join("portada.typ"))
        .arg(dir.join("portada.png"))
        .kill_on_drop(true)
        .output();
    let salida = tokio::time::timeout(Duration::from_secs(60), orden)
        .await
        .map_err(|_| anyhow::anyhow!("typst tardó demasiado con la portada"))?
        .map_err(|e| anyhow::anyhow!("no se pudo ejecutar typst: {e}"))?;
    if !salida.status.success() {
        anyhow::bail!("typst falló con la portada: {}", String::from_utf8_lossy(&salida.stderr));
    }
    let png = tokio::fs::read(dir.join("portada.png")).await?;

    // A grises y JPEG: la miniatura pesa poco y se ve nítida en tinta electrónica
    let jpeg = tokio::task::spawn_blocking(move || -> anyhow::Result<Vec<u8>> {
        let gris = image::load_from_memory(&png)?.into_luma8();
        let mut out = std::io::Cursor::new(Vec::new());
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88).encode_image(&gris)?;
        Ok(out.into_inner())
    })
    .await??;
    Ok(jpeg)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Compone la portada de cada tema. Necesita Typst: `cargo test -- --ignored portada`.
    /// Con GACETIN_PORTADA_MUESTRAS=<carpeta> guarda los JPEG para mirarlos.
    #[tokio::test]
    #[ignore]
    async fn portada_cada_tema() {
        let titulos = [
            "El faro que volvió a encenderse después de treinta años apagado",
            "Cómo aprendí a programar mi propio lector de noticias",
            "La librería del barrio que sobrevivió a todo",
            "Diez discos para una tarde de lluvia",
            "Notas desde un tren nocturno",
            "El huerto en la azotea, un año después",
            "Por qué volví a escribir cartas a mano",
        ];
        let articulos: Vec<Item> = titulos
            .iter()
            .enumerate()
            .map(|(i, t)| Item {
                id: i as i64,
                title: t.to_string(),
                link: None,
                author: Some("Marina Soler".into()),
                published: None,
                summary: Some("<p>Un grupo de vecinos reunió piezas y paciencia para que la linterna girase otra vez sobre la bahía.</p>".into()),
                content: None,
                feed_title: Some(["El Faro de Papel", "Bitácora", "Calle Mayor", "Surcos", "Andenes", "Raíces", "Tinta"][i].into()),
                image: if i == 0 { Some("foto".into()) } else { None },
                recommended_by: None,
                comment: None,
            })
            .collect();
        // Foto de prueba: un degradado con un círculo (sin red)
        let img = image::GrayImage::from_fn(800, 500, |x, y| {
            let (dx, dy) = (x as f32 - 400.0, y as f32 - 250.0);
            image::Luma([if dx * dx + dy * dy < 150.0 * 150.0 { 235 } else { (x * 200 / 800) as u8 + 20 }])
        });
        let mut jpg = std::io::Cursor::new(Vec::new());
        img.write_to(&mut jpg, image::ImageFormat::Jpeg).unwrap();
        let con_foto: HashMap<String, Vec<u8>> = [("foto".to_string(), jpg.into_inner())].into();
        for (sufijo, fotos) in [("", HashMap::new()), ("-foto", con_foto)] {
            for tema in TEMAS {
                let jpeg = componer("Elena", &articulos, &[], &fotos, "dia", tema, "es")
                    .await
                    .unwrap_or_else(|e| panic!("{tema}: {e}"));
                assert!(jpeg.starts_with(&[0xFF, 0xD8]));
                if let Ok(d) = std::env::var("GACETIN_PORTADA_MUESTRAS") {
                    std::fs::write(std::path::Path::new(&d).join(format!("{tema}{sufijo}.jpg")), &jpeg).unwrap();
                }
            }
        }
    }
}

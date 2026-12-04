//! Edición en PDF, maquetada como periódico según el tema elegido. La compone Typst (`typst` en el PATH,
//! o la ruta de `GACETIN_TYPST`). El contenido de los feeds viaja como datos JSON, nunca como código Typst.
use crate::clean;
use crate::epub::{self, Item, Social};
use crate::temas;
use chrono::Local;
use ego_tree::NodeRef;
use scraper::{Html, Node};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;

const PLANTILLA: &str = include_str!("../assets/pdf/edicion.typ");
const LOGO: &[u8] = include_bytes!("../assets/UnifrakturMaguntia-Book.ttf");
/// Una sola composición a la vez: el servidor tiene poca máquina.
static TURNO: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
/// Tope de artículos y de texto por artículo, para que el adjunto quepa en un correo.
const MAX_ARTICULOS: usize = 40;
const MAX_CARACTERES: usize = 14_000;

/// Carpeta temporal que se borra sola, también si algo falla.
struct Carpeta(PathBuf);
impl Drop for Carpeta {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn cerrar(bloques: &mut Vec<(String, String)>, suelto: &mut String, tipo: &str) {
    let texto = suelto.split_whitespace().collect::<Vec<_>>().join(" ");
    if !texto.is_empty() {
        bloques.push((tipo.to_string(), texto));
    }
    suelto.clear();
}

/// Recorre el HTML limpio y lo reduce a bloques de texto: párrafo («p»), título («h»), cita («c») y lista («l»).
fn recorrer(nodo: NodeRef<Node>, tipo: &str, bloques: &mut Vec<(String, String)>, suelto: &mut String) {
    for hijo in nodo.children() {
        match hijo.value() {
            Node::Text(t) => suelto.push_str(t),
            Node::Element(el) => {
                let nuevo = match el.name() {
                    "p" | "div" | "figcaption" | "pre" | "tr" | "dt" | "dd" => Some(if tipo == "c" { "c" } else { "p" }),
                    "h3" | "h4" | "h5" | "h6" => Some("h"),
                    "blockquote" => Some("c"),
                    "li" => Some("l"),
                    "br" => {
                        cerrar(bloques, suelto, tipo);
                        None
                    }
                    _ => None,
                };
                match nuevo {
                    Some(n) => {
                        cerrar(bloques, suelto, tipo);
                        recorrer(hijo, n, bloques, suelto);
                        cerrar(bloques, suelto, n);
                    }
                    None => recorrer(hijo, tipo, bloques, suelto),
                }
            }
            _ => {}
        }
    }
}

fn bloques(html: &str) -> Vec<Value> {
    let doc = Html::parse_fragment(&clean::clean(html, false));
    let (mut lista, mut suelto) = (Vec::new(), String::new());
    recorrer(doc.tree.root(), "p", &mut lista, &mut suelto);
    cerrar(&mut lista, &mut suelto, "p");
    let mut usados = 0usize;
    let mut salida = Vec::new();
    for (t, x) in lista {
        if usados >= MAX_CARACTERES {
            salida.push(json!({"t": "p", "x": "…"}));
            break;
        }
        usados += x.chars().count();
        salida.push(json!({"t": t, "x": x}));
    }
    salida
}

/// Grises → tinta oscura y rosa.
fn bitono(datos: &[u8]) -> Option<Vec<u8>> {
    let gris = image::load_from_memory(datos).ok()?.to_luma8();
    let (oscuro, claro) = ([26.0f32, 6.0, 16.0], [255.0f32, 92.0, 162.0]);
    let color = image::RgbImage::from_fn(gris.width(), gris.height(), |x, y| {
        let v = gris.get_pixel(x, y).0[0] as f32 / 255.0;
        image::Rgb(std::array::from_fn(|i| (oscuro[i] + (claro[i] - oscuro[i]) * v) as u8))
    });
    let mut salida = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut salida, 80).encode_image(&image::DynamicImage::ImageRgb8(color)).ok()?;
    Some(salida)
}

#[allow(clippy::too_many_arguments)]
pub async fn build(
    imagenes: &dyn crate::images::FuenteImagenes,
    display_name: &str,
    articles: &[Item],
    friends: &[Item],
    social: &HashMap<i64, Social>,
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

    // La portada la abre lo propio; después, lo recomendado que no esté ya
    let mut vistos = HashSet::new();
    let todos: Vec<&Item> = articles.iter().chain(friends).filter(|a| vistos.insert(a.id)).take(MAX_ARTICULOS).collect();

    // El diario clásico y el fanzine imprimen en blanco y negro; el tabloide y el digital, en color
    let color = matches!(tema, "noir" | "contemporaneo");
    let urls: Vec<String> = todos.iter().filter_map(|a| a.image.clone()).collect();
    let fotos = imagenes.obtener(urls, color).await;

    let carpeta = Carpeta(std::env::temp_dir().join(format!("gacetin-pdf-{}", uuid::Uuid::new_v4())));
    let dir = carpeta.0.as_path();
    tokio::fs::create_dir_all(dir.join("img")).await?;
    tokio::fs::create_dir_all(dir.join("fonts")).await?;
    tokio::fs::write(dir.join("fonts/UnifrakturMaguntia-Book.ttf"), LOGO).await?;
    let (_, fuentes) = temas::estilo(tema);
    for (nombre, datos) in &fuentes {
        let datos: &[u8] = datos;
        tokio::fs::write(dir.join("fonts").join(nombre.to_string()), datos).await?;
    }

    // El fanzine imprime las fotos en bitono rosa, como en la web
    let fotos: HashMap<String, Vec<u8>> = if tema == "punk" {
        fotos.into_iter().map(|(u, datos)| { let b = bitono(&datos).unwrap_or(datos); (u, b) }).collect()
    } else {
        fotos
    };

    let mut lista = Vec::new();
    for (i, a) in todos.iter().enumerate() {
        let mut foto = Value::Null;
        if let Some(datos) = a.image.as_ref().and_then(|u| fotos.get(u)) {
            let ruta = format!("img/i{i}.jpg");
            tokio::fs::write(dir.join(&ruta), datos).await?;
            foto = Value::String(ruta);
        }
        let resumen = a.summary.as_deref().filter(|s| !s.is_empty()).or(a.content.as_deref()).unwrap_or("");
        let s = social.get(&a.id);
        lista.push(json!({
            "titulo": a.title,
            "fuente": a.feed_title.clone().unwrap_or_default(),
            "autor": a.author.clone().unwrap_or_default(),
            "fecha": a
                .published
                .as_deref()
                .and_then(|f| chrono::DateTime::parse_from_rfc3339(f).ok())
                .map(|f| temas::fecha_corta(&f.with_timezone(&Local), idioma))
                .unwrap_or_default(),
            "entradilla": clean::text(resumen, Some(240)),
            "foto": foto,
            "enlace": a.link.as_deref().filter(|l| l.starts_with("http")).map(|l| crate::feeds::con_utm(l, &format!("pdf-{tipo_ed}"))).unwrap_or_default(),
            "recomendado": a.recommended_by.clone().unwrap_or_default(),
            "comentario": a.comment.clone().unwrap_or_default(),
            "bloques": bloques(a.content.as_deref().or(a.summary.as_deref()).unwrap_or("")),
            "recs": s.map(|s| s.recs.iter().map(|(n, c)| json!({"nombre": n, "texto": c})).collect::<Vec<_>>()).unwrap_or_default(),
            "subrayados": s.map(|s| s.hls.iter().map(|(n, x, _)| json!({"nombre": n, "texto": x})).collect::<Vec<_>>()).unwrap_or_default(),
        }));
    }

    let datos = json!({
        "tema": if epub::TEMAS.contains(&tema) { tema } else { "clasico" },
        "idioma": idioma,
        "lema": t.lema,
        "fecha": temas::fecha_larga(&now, idioma),
        "edicion": format!("{nombre_tipo} {} {display_name}", t.de),
        "total": format!("{} {}", lista.len(), t.articulos),
        "portada": t.portada,
        "amigos": t.amigos,
        "recomendado_por": t.recomendado_por,
        "dicen_otros": t.dicen_otros,
        "lo_recomienda": t.lo_recomienda,
        "subrayado_por": t.subrayado_por,
        "original": t.original,
        "vacio": t.vacio,
        "articulos": lista,
    });
    tokio::fs::write(dir.join("datos.json"), serde_json::to_vec(&datos)?).await?;
    tokio::fs::write(dir.join("edicion.typ"), PLANTILLA).await?;

    let _turno = TURNO.acquire().await?;
    let typst = std::env::var("GACETIN_TYPST").unwrap_or_else(|_| "typst".into());
    let orden = tokio::process::Command::new(typst)
        .arg("compile")
        .arg("--root")
        .arg(dir)
        .arg("--font-path")
        .arg(dir.join("fonts"))
        .arg(dir.join("edicion.typ"))
        .arg(dir.join("edicion.pdf"))
        .kill_on_drop(true)
        .output();
    let salida = tokio::time::timeout(Duration::from_secs(120), orden)
        .await
        .map_err(|_| anyhow::anyhow!("typst tardó demasiado"))?
        .map_err(|e| anyhow::anyhow!("no se pudo ejecutar typst: {e}"))?;
    if !salida.status.success() {
        anyhow::bail!("typst falló: {}", String::from_utf8_lossy(&salida.stderr));
    }
    Ok(tokio::fs::read(dir.join("edicion.pdf")).await?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separa_bloques() {
        let b = bloques("<p>uno <b>dos</b></p><h2>Título</h2><blockquote><p>cita</p></blockquote><ul><li>a</li></ul>suelto<script>x()</script>");
        let v: Vec<(String, String)> = b.iter().map(|x| (x["t"].as_str().unwrap().into(), x["x"].as_str().unwrap().into())).collect();
        let esperado = [("p", "uno dos"), ("h", "Título"), ("c", "cita"), ("l", "a"), ("p", "suelto")];
        assert_eq!(v, esperado.map(|(a, b)| (a.to_string(), b.to_string())));
    }

    /// Compone un PDF por tema. Necesita Typst instalado: `cargo test -- --ignored`.
    /// Con `GACETIN_PDF_MUESTRAS=carpeta` deja los archivos para revisarlos.
    #[tokio::test]
    #[ignore]
    async fn compone_cada_tema() {
        let articulo = |id: i64| Item {
            id,
            title: format!("El faro que volvió a encenderse #{id} @casa <vecinos>"),
            link: Some("https://ejemplo.invalid/faro".into()),
            author: Some("Marina Soler".into()),
            published: Some("2026-11-26T08:00:00Z".into()),
            summary: Some("<p>Un grupo de vecinos reunió piezas y paciencia.</p>".into()),
            content: Some("<p>Un grupo de vecinos reunió piezas y paciencia para que la linterna girase otra vez.</p>".repeat(12)),
            image: None,
            feed_title: Some("El Faro de Papel".into()),
            recommended_by: None,
            comment: None,
        };
        let articulos: Vec<Item> = (1..=8).map(articulo).collect();
        let http = reqwest::Client::new();
        let dir = std::env::temp_dir().join("gacetin-img");
        let imagenes = crate::images::Local { http: &http, dir: &dir };
        for tema in epub::TEMAS {
            let pdf = build(&imagenes, "Elena", &articulos, &[], &HashMap::new(), "dia", tema, "es")
                .await
                .unwrap_or_else(|e| panic!("{tema}: {e}"));
            assert!(pdf.starts_with(b"%PDF"));
            if let Ok(d) = std::env::var("GACETIN_PDF_MUESTRAS") {
                std::fs::write(PathBuf::from(&d).join(format!("{tema}.pdf")), &pdf).unwrap();
            }
        }
    }
}

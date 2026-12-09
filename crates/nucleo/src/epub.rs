//! Edición del día/semana/mes como EPUB 3 con aspecto de periódico (pensado para e-ink).
use crate::clean;
use crate::temas::{self, Textos};
pub use crate::temas::{IDIOMAS, TEMAS};
use chrono::{Datelike, Local};
use regex::Regex;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::sync::LazyLock;
use zip::write::SimpleFileOptions;

const CSS: &str = include_str!("../assets/edicion.css");
const FONT: &[u8] = include_bytes!("../assets/UnifrakturMaguntia-Book.ttf");
static IMG_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"<img\b[^>]*?src="([^"]+)"[^>]*/>"#).unwrap());

pub const MESES: [&str; 12] = [
    "enero", "febrero", "marzo", "abril", "mayo", "junio", "julio", "agosto", "septiembre", "octubre", "noviembre", "diciembre",
];
const DIAS: [&str; 7] = ["lunes", "martes", "miércoles", "jueves", "viernes", "sábado", "domingo"];

/// tipo → (nombre, días, máx. artículos, máx. fotos por artículo)
pub fn tipo(t: &str) -> Option<(&'static str, i64, i64, usize)> {
    match t {
        "dia" => Some(("Edición diaria", 1, 40, 8)),
        "semana" => Some(("Edición semanal", 7, 80, 4)),
        "mes" => Some(("Edición mensual", 30, 150, 2)),
        _ => None,
    }
}

pub fn fecha_larga<D: Datelike>(d: &D) -> String {
    format!("{} {} de {} de {}", DIAS[d.weekday().num_days_from_monday() as usize], d.day(), MESES[d.month0() as usize], d.year())
}

#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct Item {
    pub id: i64,
    pub title: String,
    pub link: Option<String>,
    pub author: Option<String>,
    pub published: Option<String>,
    pub summary: Option<String>,
    pub content: Option<String>,
    pub image: Option<String>,
    pub feed_title: Option<String>,
    #[sqlx(default)]
    pub recommended_by: Option<String>,
    #[sqlx(default)]
    pub comment: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Social {
    pub recs: Vec<(String, String)>,         // (nombre, comentario)
    pub hls: Vec<(String, String, String)>, // (nombre, texto, nota)
}

fn esc(s: &str) -> String {
    html_escape::encode_double_quoted_attribute(s).into_owned()
}

fn xhtml(title: &str, body: &str) -> String {
    // (el idioma del documento va en el content.opf)
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE html>\n<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\" lang=\"es\" xml:lang=\"es\"><head><meta charset=\"utf-8\"/><title>{}</title><link rel=\"stylesheet\" type=\"text/css\" href=\"estilo.css\"/></head><body>{body}</body></html>",
        esc(title)
    )
}

fn social_html(s: Option<&Social>, t: &Textos) -> String {
    let Some(s) = s.filter(|s| !s.recs.is_empty() || !s.hls.is_empty()) else { return String::new() };
    let mut out = format!(r#"<div class="lectores"><h2 class="seccion">{}</h2>"#, t.dicen_otros);
    for (name, comment) in &s.recs {
        let com = if comment.is_empty() { String::new() } else { format!(": «{}»", esc(comment)) };
        out += &format!(r#"<p class="amigo">{} {}{com}</p>"#, esc(name), t.lo_recomienda);
    }
    for (name, text, note) in &s.hls {
        out += &format!(r#"<blockquote class="subrayado">{}</blockquote><p class="firma">{} {}</p>"#, esc(text), t.subrayado_por, esc(name));
        if !note.is_empty() {
            out += &format!(r#"<p class="amigo">{}</p>"#, esc(note));
        }
    }
    out + "</div>"
}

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
    let (_, _, _, max_imgs) = tipo(tipo_ed).unwrap_or(tipo("dia").unwrap());
    let nombre_tipo = match tipo_ed {
        "semana" => t.semanal,
        "mes" => t.mensual,
        _ => t.diaria,
    };
    let edition_title = match tipo_ed {
        "mes" => format!("Gacetín · {}", temas::mes(&now, idioma)),
        "semana" => format!("Gacetín · {} {}", t.semana_del, temas::fecha_corta(&now, idioma)),
        _ => format!("Gacetín · {}", temas::fecha_corta(&now, idioma)),
    };
    let (css_tema, fuentes_tema) = temas::estilo(tema);

    // Artículos únicos (uno recomendado puede estar también en tus fuentes)
    let mut order: Vec<i64> = Vec::new();
    let mut all: HashMap<i64, &Item> = HashMap::new();
    for a in friends.iter().chain(articles) {
        if !all.contains_key(&a.id) {
            order.push(a.id);
            all.insert(a.id, a);
        }
    }
    let bodies: HashMap<i64, String> = all
        .iter()
        .map(|(id, a)| (*id, clean::clean(a.content.as_deref().or(a.summary.as_deref()).unwrap_or(""), true)))
        .collect();

    // Imágenes: todas de una vez, incrustadas en grises
    let mut wanted = Vec::new();
    for id in &order {
        let a = all[id];
        if let Some(i) = &a.image {
            wanted.push(i.clone());
        }
        wanted.extend(
            IMG_TAG.captures_iter(&bodies[id]).take(max_imgs).map(|c| html_escape::decode_html_entities(&c[1]).into_owned()),
        );
    }
    let fetched = imagenes.obtener(wanted, false).await;

    // Portada en imagen (miniatura en la biblioteca y primera página). Si falla, la edición sale sin ella.
    let cubierta = match crate::portada::componer(display_name, articles, friends, &fetched, tipo_ed, tema, idioma).await {
        Ok(jpeg) => Some(jpeg),
        Err(e) => {
            tracing::warn!("portada de la edición: {e}");
            None
        }
    };
    let mut img_files: Vec<(String, String)> = Vec::new(); // (url, archivo)
    let mut local = |url: &str| -> Option<String> {
        if !fetched.contains_key(url) {
            return None;
        }
        if let Some((_, f)) = img_files.iter().find(|(u, _)| u == url) {
            return Some(f.clone());
        }
        let f = format!("img/i{}.jpg", img_files.len() + 1);
        img_files.push((url.to_string(), f.clone()));
        Some(f)
    };

    let mut files: Vec<(String, String, String)> = Vec::new(); // (archivo, id, contenido)

    // Portada: solo texto (las fotos van dentro de los artículos)
    let sumario = |a: &Item, principal: bool| -> String {
        let cls = if principal { "sumario principal" } else { "sumario" };
        let firma: Vec<&str> = [a.feed_title.as_deref(), a.author.as_deref()].into_iter().flatten().collect();
        let mut extra = String::new();
        if let Some(by) = &a.recommended_by {
            extra = format!(r#"<p class="amigo">{} {}"#, t.recomendado_por, esc(by));
            match a.comment.as_deref().filter(|c| !c.is_empty()) {
                Some(c) => extra += &format!(": «{}»</p>", esc(c)),
                None => extra += "</p>",
            }
        }
        let entr = clean::text(a.summary.as_deref().filter(|s| !s.is_empty()).or(a.content.as_deref()).unwrap_or(""), Some(220));
        format!(
            r#"<div class="{cls}"><p class="firma">{}</p><p class="titular"><a href="a{}.xhtml">{}</a></p><p class="entradilla">{}</p>{extra}</div>"#,
            esc(&firma.join(" · ")),
            a.id,
            esc(&a.title),
            esc(&entr)
        )
    };
    let mut portada = format!(
        r#"<div class="cabecera"><p class="nombre logo">Gacetín</p><p class="lema">{}</p><p class="franja">{} · {nombre_tipo} {} {} · {} {}</p></div>"#,
        t.lema,
        esc(&temas::fecha_larga(&now, idioma)),
        t.de,
        esc(display_name),
        all.len(),
        t.articulos
    );
    if !articles.is_empty() {
        portada += &format!(r#"<h2 class="seccion">{}</h2>"#, t.portada);
        for (i, a) in articles.iter().enumerate() {
            portada += &sumario(a, i == 0);
        }
    }
    if !friends.is_empty() {
        portada += &format!(r#"<h2 class="seccion">{}</h2>"#, t.amigos);
        for a in friends {
            portada += &sumario(a, false);
        }
    }
    if all.is_empty() {
        portada += &format!("<p>{}</p>", t.vacio);
    }
    files.push(("portada.xhtml".into(), "portada".into(), xhtml(&edition_title, &portada)));

    for id in &order {
        let a = all[id];
        let mut count = 0usize;
        let mut usadas: HashSet<String> = HashSet::new();
        let cuerpo = IMG_TAG
            .replace_all(&bodies[id], |c: &regex::Captures| {
                count += 1;
                if count > max_imgs {
                    return String::new();
                }
                match local(&html_escape::decode_html_entities(&c[1])) {
                    Some(src) if usadas.insert(src.clone()) => format!(r#"<img src="{src}" alt=""/>"#),
                    _ => String::new(), // misma foto repetida (portada + texto) o no disponible
                }
            })
            .into_owned();
        let mut cabecera = String::new();
        if let Some(src) = a.image.as_deref().and_then(&mut local) {
            if !cuerpo.contains(&src) {
                cabecera = format!(r#"<div class="foto principal-foto"><img src="{src}" alt=""/></div>"#);
            }
        }
        let pub_date = a.published.as_deref().unwrap_or("").chars().take(10).collect::<String>();
        let body = format!(
            r#"<p class="cintillo logo">Gacetín</p><article><p class="antetitulo">{}</p><h1>{}</h1><p class="firma">{} {}</p>{cabecera}{cuerpo}{}<p class="fin">❦</p><p class="fuente">{} {}</p></article>"#,
            esc(a.feed_title.as_deref().unwrap_or("")),
            esc(&a.title),
            esc(a.author.as_deref().unwrap_or("")),
            esc(&pub_date),
            social_html(social.get(id), &t),
            t.original,
            esc(&crate::feeds::con_utm(a.link.as_deref().unwrap_or(""), &format!("edicion-{tipo_ed}")))
        );
        files.push((format!("a{id}.xhtml"), format!("a{id}"), xhtml(&a.title, &body)));
    }

    let nav_items: String = files
        .iter()
        .map(|(f, id, _)| {
            let titulo = if id == "portada" { t.portada.to_string() } else { all[&id[1..].parse::<i64>().unwrap()].title.clone() };
            format!(r#"<li><a href="{f}">{}</a></li>"#, esc(&titulo))
        })
        .collect();
    let nav = xhtml(t.indice, &format!(r#"<nav epub:type="toc" id="toc"><h1>{}</h1><ol>{nav_items}</ol></nav>"#, t.indice));
    let mut manifest: String =
        files.iter().map(|(f, id, _)| format!(r#"<item id="{id}" href="{f}" media-type="application/xhtml+xml"/>"#)).collect();
    manifest += &img_files.iter().enumerate().map(|(i, (_, f))| format!(r#"<item id="img{i}" href="{f}" media-type="image/jpeg"/>"#)).collect::<String>();
    let fuentes_manifest: String = fuentes_tema
        .iter()
        .enumerate()
        .map(|(i, (n, _))| format!("<item id=\"fuente-tema{i}\" href=\"fonts/{n}\" media-type=\"font/ttf\"/>\n"))
        .collect();
    let mut spine: String = files.iter().map(|(_, id, _)| format!(r#"<itemref idref="{id}"/>"#)).collect();
    let mut cover_meta = String::new();
    let cubierta_xhtml = cubierta.as_ref().map(|_| {
        manifest += r#"<item id="cover-img" href="img/portada.jpg" media-type="image/jpeg" properties="cover-image"/><item id="cubierta" href="cubierta.xhtml" media-type="application/xhtml+xml" properties="svg"/>"#;
        spine = format!(r#"<itemref idref="cubierta" linear="yes"/>{spine}"#);
        cover_meta = r#"<meta name="cover" content="cover-img"/>"#.to_string();
        // Página a sangre: SVG que escala la imagen a la pantalla sin márgenes
        format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE html>\n<html xmlns=\"http://www.w3.org/1999/xhtml\" xmlns:epub=\"http://www.idpf.org/2007/ops\"><head><meta charset=\"utf-8\"/><title>{}</title><style>html,body{{margin:0;padding:0;height:100%;}}svg{{display:block;width:100%;height:100%;}}</style></head><body><svg xmlns=\"http://www.w3.org/2000/svg\" xmlns:xlink=\"http://www.w3.org/1999/xlink\" version=\"1.1\" width=\"100%\" height=\"100%\" viewBox=\"0 0 1228 1638\" preserveAspectRatio=\"xMidYMid meet\"><image width=\"1228\" height=\"1638\" xlink:href=\"img/portada.jpg\"/></svg></body></html>",
            esc(&edition_title)
        )
    });
    let opf = format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="bookid" xml:lang="es">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
<dc:identifier id="bookid">urn:uuid:{}</dc:identifier>
<dc:title>{}</dc:title>
<dc:creator>Gacetín</dc:creator>
<dc:language>{idioma}</dc:language>
<dc:date>{}</dc:date>
<meta property="dcterms:modified">{}</meta>
{cover_meta}
</metadata>
<manifest>
<item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
<item id="css" href="estilo.css" media-type="text/css"/>
<item id="logo-font" href="fonts/UnifrakturMaguntia-Book.ttf" media-type="font/ttf"/>
{fuentes_manifest}{manifest}
</manifest>
<spine>{spine}</spine>
</package>"#,
        uuid::Uuid::new_v4(),
        esc(&edition_title),
        now.format("%Y-%m-%d"),
        chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ")
    );

    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut z = zip::ZipWriter::new(&mut buf);
        let stored = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        let deflated = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        z.start_file("mimetype", stored)?;
        z.write_all(b"application/epub+zip")?;
        z.start_file("META-INF/container.xml", deflated)?;
        z.write_all(br#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#)?;
        let css = format!("{CSS}\n/* Tema: {tema} */\n{css_tema}");
        for (name, data) in [("OEBPS/content.opf", opf.as_bytes()), ("OEBPS/nav.xhtml", nav.as_bytes()), ("OEBPS/estilo.css", css.as_bytes())] {
            z.start_file(name, deflated)?;
            z.write_all(data)?;
        }
        z.start_file("OEBPS/fonts/UnifrakturMaguntia-Book.ttf", deflated)?;
        z.write_all(FONT)?;
        for (nombre, datos) in &fuentes_tema {
            z.start_file(format!("OEBPS/fonts/{nombre}"), deflated)?;
            z.write_all(datos)?;
        }
        for (f, _, content) in &files {
            z.start_file(format!("OEBPS/{f}"), deflated)?;
            z.write_all(content.as_bytes())?;
        }
        if let (Some(jpeg), Some(pagina)) = (&cubierta, &cubierta_xhtml) {
            z.start_file("OEBPS/img/portada.jpg", stored)?;
            z.write_all(jpeg)?;
            z.start_file("OEBPS/cubierta.xhtml", deflated)?;
            z.write_all(pagina.as_bytes())?;
        }
        for (url, f) in &img_files {
            z.start_file(format!("OEBPS/{f}"), stored)?;
            z.write_all(&fetched[url])?;
        }
        z.finish()?;
    }
    Ok(buf.into_inner())
}

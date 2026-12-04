//! Imágenes para e-ink: escala de grises, tamaño contenido, más contraste y nitidez, JPEG.
//! Caché en disco por URL (misma clave sha1 que la versión Python: se reutiliza la caché existente).
use futures::stream::{self, StreamExt};
use image::{DynamicImage, GrayImage, ImageReader, imageops::FilterType};
use sha1::{Digest, Sha1};
use std::collections::HashMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};

const MAX_W: u32 = 900;
const MAX_H: u32 = 1100;
const MIN_SIDE: u32 = 120;
const MAX_BYTES: usize = 15 * 1024 * 1024;

fn key(url: &str) -> String {
    hex::encode(Sha1::digest(url.as_bytes()))
}

/// Estira el histograma ignorando el 1 % de cada extremo (como ImageOps.autocontrast(cutoff=1)).
fn autocontrast(img: &mut GrayImage) {
    let mut hist = [0u64; 256];
    for p in img.pixels() {
        hist[p.0[0] as usize] += 1;
    }
    let total: u64 = hist.iter().sum();
    let cut = total / 100;
    let (mut lo, mut acc) = (0usize, 0u64);
    while lo < 255 && acc + hist[lo] <= cut {
        acc += hist[lo];
        lo += 1;
    }
    let (mut hi, mut acc) = (255usize, 0u64);
    while hi > 0 && acc + hist[hi] <= cut {
        acc += hist[hi];
        hi -= 1;
    }
    if hi <= lo {
        return;
    }
    let scale = 255.0 / (hi - lo) as f32;
    for p in img.pixels_mut() {
        let v = ((p.0[0] as f32 - lo as f32) * scale).clamp(0.0, 255.0);
        p.0[0] = v as u8;
    }
}

fn convert(data: &[u8], youtube: bool) -> Option<Vec<u8>> {
    let mut img = ImageReader::new(Cursor::new(data)).with_guessed_format().ok()?.decode().ok()?;
    // Miniaturas de YouTube (4:3 con franjas negras): recortar a 16:9
    if youtube && img.width() == 480 && img.height() == 360 {
        img = img.crop_imm(0, 45, 480, 270);
    }
    if img.width().min(img.height()) < MIN_SIDE {
        return None; // iconos, píxeles de seguimiento, emojis
    }
    // Transparencias sobre fondo blanco
    let rgba = img.to_rgba8();
    let mut gray = GrayImage::new(rgba.width(), rgba.height());
    for (x, y, p) in rgba.enumerate_pixels() {
        let [r, g, b, a] = p.0;
        let a = a as f32 / 255.0;
        let l = 0.299 * r as f32 + 0.587 * g as f32 + 0.114 * b as f32;
        gray.put_pixel(x, y, image::Luma([(l * a + 255.0 * (1.0 - a)) as u8]));
    }
    let mut img = DynamicImage::ImageLuma8(gray);
    if img.width() > MAX_W || img.height() > MAX_H {
        img = img.resize(MAX_W, MAX_H, FilterType::Lanczos3);
    }
    let mut gray = img.to_luma8();
    autocontrast(&mut gray);
    let img = DynamicImage::ImageLuma8(gray).adjust_contrast(12.0).unsharpen(1.0, 2);
    let mut out = Vec::new();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 78);
    enc.encode_image(&img).ok()?;
    Some(out)
}

/// Versión en color y a buen tamaño, para el PDF.
fn convert_color(data: &[u8], youtube: bool) -> Option<Vec<u8>> {
    let mut img = ImageReader::new(Cursor::new(data)).with_guessed_format().ok()?.decode().ok()?;
    if youtube && img.width() == 480 && img.height() == 360 {
        img = img.crop_imm(0, 45, 480, 270);
    }
    if img.width().min(img.height()) < MIN_SIDE {
        return None;
    }
    if img.width() > MAX_W || img.height() > MAX_H {
        img = img.resize(MAX_W, MAX_H, FilterType::Lanczos3);
    }
    let rgba = img.to_rgba8();
    let mut rgb = image::RgbImage::new(rgba.width(), rgba.height());
    for (x, y, p) in rgba.enumerate_pixels() {
        let [r, g, b, a] = p.0;
        let sobre_blanco = |c: u8| ((c as u32 * a as u32 + 255 * (255 - a as u32)) / 255) as u8;
        rgb.put_pixel(x, y, image::Rgb([sobre_blanco(r), sobre_blanco(g), sobre_blanco(b)]));
    }
    let mut out = Vec::new();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 80);
    enc.encode_image(&DynamicImage::ImageRgb8(rgb)).ok()?;
    Some(out)
}

async fn get(http: &reqwest::Client, dir: &Path, url: &str, color: bool) -> Option<Vec<u8>> {
    let base: PathBuf = dir.join(key(url));
    let jpg = base.with_extension(if color { "color.jpg" } else { "jpg" });
    let skip = base.with_extension("skip");
    if let Ok(b) = tokio::fs::read(&jpg).await {
        return Some(b);
    }
    if tokio::fs::try_exists(&skip).await.unwrap_or(false) {
        return None;
    }
    let result = async {
        if !crate::red::permitida(url) {
            return None;
        }
        let res = http.get(url).timeout(std::time::Duration::from_secs(15)).send().await.ok()?;
        if !res.status().is_success() {
            return None;
        }
        let bytes = res.bytes().await.ok()?;
        if bytes.len() > MAX_BYTES {
            return None;
        }
        let youtube = url.contains("img.youtube.com");
        tokio::task::spawn_blocking(move || if color { convert_color(&bytes, youtube) } else { convert(&bytes, youtube) }).await.ok().flatten()
    }
    .await;
    match result {
        Some(b) => {
            let _ = tokio::fs::write(&jpg, &b).await;
            Some(b)
        }
        None => {
            let _ = tokio::fs::write(&skip, b"").await;
            None
        }
    }
}

/// Descarga varias a la vez (6 en paralelo). Devuelve solo las que se pudieron preparar.
pub async fn get_many(http: &reqwest::Client, dir: &Path, urls: Vec<String>) -> HashMap<String, Vec<u8>> {
    varias(http, dir, urls, false).await
}

/// Como `get_many`, pero en color (PDF).
pub async fn get_many_color(http: &reqwest::Client, dir: &Path, urls: Vec<String>) -> HashMap<String, Vec<u8>> {
    varias(http, dir, urls, true).await
}

async fn varias(http: &reqwest::Client, dir: &Path, urls: Vec<String>, color: bool) -> HashMap<String, Vec<u8>> {
    let _ = tokio::fs::create_dir_all(dir).await;
    let mut unique = Vec::new();
    for u in urls {
        if (u.starts_with("http://") || u.starts_with("https://")) && !unique.contains(&u) {
            unique.push(u);
        }
    }
    stream::iter(unique)
        .map(|u| async move {
            let data = get(http, dir, &u, color).await;
            (u, data)
        })
        .buffer_unordered(6)
        .filter_map(|(u, d)| async move { d.map(|d| (u, d)) })
        .collect()
        .await
}

/// De dónde salen las imágenes de una edición: de la caché local o del servicio de imágenes por gRPC.
pub trait FuenteImagenes: Send + Sync {
    fn obtener<'a>(&'a self, urls: Vec<String>, color: bool) -> futures::future::BoxFuture<'a, HashMap<String, Vec<u8>>>;
}

/// Descarga y caché en este mismo nodo (lo usa el servicio de imágenes).
pub struct Local<'a> {
    pub http: &'a reqwest::Client,
    pub dir: &'a Path,
}

impl FuenteImagenes for Local<'_> {
    fn obtener<'a>(&'a self, urls: Vec<String>, color: bool) -> futures::future::BoxFuture<'a, HashMap<String, Vec<u8>>> {
        Box::pin(varias(self.http, self.dir, urls, color))
    }
}

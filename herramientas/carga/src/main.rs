//! Generador de carga de Gacetín distribuido (laboratorio del trabajo de grado).
//!
//! Mantiene un número FIJO de usuarios simulados durante toda la ventana de medición, cada uno recorriendo
//! una mezcla de operaciones con una pausa constante entre ellas. Al terminar imprime (y guarda en JSON)
//! los contadores por operación y código, y las latencias p50/p95/p99: son la referencia con la que se
//! compara lo que mide el agente de telemetría.
//!
//! Subcomandos:
//!   carga feeds    --escuchar 0.0.0.0:8099 [--feeds 40]
//!       Sirve feeds RSS sintéticos (con imágenes) para no depender de internet en el laboratorio.
//!   carga sembrar  --base http://pasarela:8080 --feeds-url http://cargador:8099 [--usuarios 50] [--feeds 40]
//!       Crea los usuarios carga_0001… y los suscribe a feeds sintéticos y a otros usuarios.
//!   carga correr   --base http://pasarela:8080 [--usuarios 50] [--duracion 600] [--pausa-ms 1000]
//!                  [--mezcla portada:40,articulo:25,…] [--grpc-directo http://lectores:50051] [--salida informe.json]
use nucleo::rpc::{lectores_client::LectoresClient, Credencial, Peticion};
use rand::Rng;
use rand::seq::SliceRandom;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const CLAVE: &str = "carga-gacetin-2026";

struct Args(HashMap<String, String>);

impl Args {
    fn leer() -> (String, Args) {
        let v: Vec<String> = std::env::args().skip(1).collect();
        let sub = v.first().cloned().unwrap_or_default();
        let mut m = HashMap::new();
        let mut i = 1;
        while i < v.len() {
            if let Some(k) = v[i].strip_prefix("--") {
                match v.get(i + 1).filter(|x| !x.starts_with("--")) {
                    Some(val) => {
                        m.insert(k.to_string(), val.clone());
                        i += 2;
                    }
                    None => {
                        m.insert(k.to_string(), "1".into());
                        i += 1;
                    }
                }
            } else {
                i += 1;
            }
        }
        (sub, Args(m))
    }
    fn s(&self, k: &str, d: &str) -> String {
        self.0.get(k).cloned().unwrap_or_else(|| d.into())
    }
    fn n(&self, k: &str, d: u64) -> u64 {
        self.0.get(k).and_then(|v| v.parse().ok()).unwrap_or(d)
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let (sub, a) = Args::leer();
    match sub.as_str() {
        "feeds" => servir_feeds(&a.s("escuchar", "0.0.0.0:8099"), a.n("feeds", 40)).await,
        "sembrar" => sembrar(&a).await,
        "correr" => correr(&a).await,
        _ => {
            eprintln!("uso: carga feeds|sembrar|correr [opciones]  (ver la cabecera de herramientas/carga/src/main.rs)");
            std::process::exit(2)
        }
    }
}

fn usuario(i: u64) -> String {
    format!("carga_{i:04}")
}

// ---------- feeds sintéticos ----------

/// Cada feed tiene 20 artículos; cada 10 minutos «se publica» uno nuevo, así el refresco siempre encuentra novedades.
async fn servir_feeds(dir: &str, n: u64) -> anyhow::Result<()> {
    use axum::{Router, extract::Path, http::header, response::IntoResponse, routing::get};
    let jpeg = Arc::new(imagen_prueba());
    let app = Router::new()
        .route(
            "/feed/{n}",
            get(move |Path(nombre): Path<String>| async move {
                let id: u64 = nombre.trim_end_matches(".xml").parse().unwrap_or(0);
                ([(header::CONTENT_TYPE, "application/rss+xml; charset=utf-8")], rss(id)).into_response()
            }),
        )
        .route(
            "/img/{n}",
            get(move || {
                let jpeg = jpeg.clone();
                async move { ([(header::CONTENT_TYPE, "image/jpeg")], (*jpeg).clone()).into_response() }
            }),
        );
    println!("feeds sintéticos 0..{n} en http://{dir}/feed/<n>.xml");
    axum::serve(tokio::net::TcpListener::bind(dir).await?, app).await?;
    Ok(())
}

fn rss(feed: u64) -> String {
    let ahora = chrono::Utc::now();
    let tick = ahora.timestamp() / 600;
    let mut items = String::new();
    for k in 0..20 {
        let n = tick - k;
        let fecha = chrono::DateTime::from_timestamp(n * 600, 0).unwrap_or(ahora).to_rfc2822();
        let parrafos: String = (0..6)
            .map(|p| format!("<p>Párrafo {p} del artículo {n} del blog {feed}. Texto de relleno para que las ediciones tengan un tamaño realista: lorem ipsum dolor sit amet, consectetur adipiscing elit, sed do eiusmod tempor incididunt ut labore et dolore magna aliqua.</p>"))
            .collect();
        items.push_str(&format!(
            "<item><title>Artículo {n} del blog {feed}</title><link>http://blog{feed}.lab/{n}</link><guid>blog{feed}-{n}</guid>\
             <pubDate>{fecha}</pubDate><author>autor{feed}@blog.lab (Autora {feed})</author>\
             <description><![CDATA[<img src=\"/img/{n}.jpg\"/>{parrafos}]]></description></item>"
        ));
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><rss version=\"2.0\"><channel><title>Blog sintético {feed}</title>\
         <link>http://blog{feed}.lab/</link><description>Feed de laboratorio {feed}</description>{items}</channel></rss>"
    )
}

fn imagen_prueba() -> Vec<u8> {
    let img = image::RgbImage::from_fn(640, 400, |x, y| image::Rgb([(x % 256) as u8, (y % 256) as u8, ((x + y) % 256) as u8]));
    let mut out = std::io::Cursor::new(Vec::new());
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 80).encode_image(&img).expect("jpeg");
    out.into_inner()
}

// ---------- siembra ----------

fn cliente_http() -> reqwest::Client {
    reqwest::Client::builder().cookie_store(true).timeout(Duration::from_secs(180)).redirect(reqwest::redirect::Policy::none()).build().expect("http")
}

/// Registra al usuario (o entra si ya existe) y devuelve un cliente con su sesión.
async fn sesion(base: &str, nombre: &str) -> anyhow::Result<reqwest::Client> {
    let c = cliente_http();
    let cuerpo = json!({"username": nombre, "password": CLAVE, "display_name": nombre.replace('_', " ")});
    let r = c.post(format!("{base}/api/auth/registro")).json(&cuerpo).send().await?;
    if !r.status().is_success() {
        let r = c.post(format!("{base}/api/auth/entrar")).json(&cuerpo).send().await?;
        anyhow::ensure!(r.status().is_success(), "no se pudo entrar como {nombre}: {}", r.status());
    }
    Ok(c)
}

async fn sembrar(a: &Args) -> anyhow::Result<()> {
    let base = a.s("base", "http://127.0.0.1:8080");
    let feeds_url = a.s("feeds-url", "http://127.0.0.1:8099");
    let (usuarios, feeds) = (a.n("usuarios", 50), a.n("feeds", 40));
    for i in 1..=usuarios {
        let nombre = usuario(i);
        let c = sesion(&base, &nombre).await?;
        let mut rng = rand::rngs::StdRng::seed_from_u64(i);
        let mut elegidos: Vec<u64> = (0..feeds).collect();
        elegidos.shuffle(&mut rng);
        for f in elegidos.iter().take(rng.gen_range(3..=8)) {
            let r = c.post(format!("{base}/api/fuentes")).json(&json!({"url": format!("{feeds_url}/feed/{f}.xml")})).send().await?;
            if !r.status().is_success() {
                eprintln!("{nombre}: feed {f}: {} {}", r.status(), r.text().await.unwrap_or_default());
            }
        }
        for _ in 0..5 {
            let otro = usuario(rng.gen_range(1..=usuarios));
            let _ = c.post(format!("{base}/api/seguir/{otro}")).send().await?;
        }
        println!("{nombre} listo");
    }
    Ok(())
}

use rand::SeedableRng;

// ---------- carga ----------

#[derive(Default)]
struct Medidas {
    /// operación → código → cuántas
    codigos: BTreeMap<String, BTreeMap<String, u64>>,
    /// operación → latencias en ms
    latencias: BTreeMap<String, Vec<f64>>,
}

type Compartidas = Arc<Mutex<Medidas>>;

fn anotar(m: &Compartidas, op: &str, codigo: String, ms: f64) {
    let mut m = m.lock().unwrap();
    *m.codigos.entry(op.into()).or_default().entry(codigo).or_default() += 1;
    m.latencias.entry(op.into()).or_default().push(ms);
}

fn mezcla(txt: &str) -> Vec<(String, u32)> {
    txt.split(',')
        .filter_map(|p| {
            let (k, v) = p.split_once(':')?;
            Some((k.trim().to_string(), v.trim().parse().ok()?))
        })
        .collect()
}

const MEZCLA: &str = "portada:35,articulo:25,recomendar:6,subrayar:6,fuentes:6,lectores:5,perfil:5,actividad:5,seguir:2,epub:3,grpc_portada:1,grpc_perfil:1";

async fn correr(a: &Args) -> anyhow::Result<()> {
    let base = a.s("base", "http://127.0.0.1:8080");
    let usuarios = a.n("usuarios", 50);
    let duracion = Duration::from_secs(a.n("duracion", 600));
    let pausa = Duration::from_millis(a.n("pausa-ms", 1000));
    let grpc = a.0.get("grpc-directo").cloned();
    let mut ops = mezcla(&a.s("mezcla", MEZCLA));
    if grpc.is_none() {
        ops.retain(|(o, _)| !o.starts_with("grpc_"));
    }
    let total: u32 = ops.iter().map(|(_, p)| p).sum();
    anyhow::ensure!(total > 0, "mezcla vacía");
    println!("{usuarios} usuarios · {}s · pausa {}ms · mezcla {:?}", duracion.as_secs(), pausa.as_millis(), ops);
    let medidas: Compartidas = Arc::default();
    let fin = Instant::now() + duracion;
    let mut tareas = Vec::new();
    for i in 1..=usuarios {
        let (base, ops, medidas, grpc) = (base.clone(), ops.clone(), medidas.clone(), grpc.clone());
        tareas.push(tokio::spawn(async move {
            // arranque escalonado para no empezar todos en el mismo milisegundo
            tokio::time::sleep(pausa.mul_f64(i as f64 / usuarios as f64)).await;
            let nombre = usuario(i);
            let c = match sesion(&base, &nombre).await {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("{nombre}: {e}");
                    return;
                }
            };
            let mut lectores = match &grpc {
                Some(url) => match LectoresClient::connect(url.clone()).await {
                    Ok(cl) => Some(cl),
                    Err(e) => {
                        eprintln!("gRPC directo: {e}");
                        None
                    }
                },
                None => None,
            };
            let token = match c.get(format!("{base}/api/kindle")).send().await {
                Ok(r) => r.json::<Value>().await.ok().and_then(|v| v["token"].as_str().map(String::from)).unwrap_or_default(),
                Err(_) => String::new(),
            };
            let mut articulos: Vec<i64> = Vec::new();
            let mut rng = rand::rngs::StdRng::seed_from_u64(i * 7919);
            while Instant::now() < fin {
                let mut x = rng.gen_range(0..total);
                let op = ops.iter().find(|(_, p)| if x < *p { true } else { x -= p; false }).map(|(o, _)| o.as_str()).unwrap_or("portada");
                let otro = usuario(rng.gen_range(1..=usuarios));
                let art = articulos.choose(&mut rng).copied();
                let inicio = Instant::now();
                let codigo: String = match op {
                    o if o.starts_with("grpc_") => match lectores.as_mut() {
                        Some(cl) => grpc_op(cl, o, &token, &otro).await,
                        None => continue,
                    },
                    _ => {
                        let req = match (op, art) {
                            ("portada", _) => c.get(format!("{base}/api/portada")),
                            ("articulo", Some(id)) => c.get(format!("{base}/api/articulo/{id}")),
                            ("recomendar", Some(id)) => c.post(format!("{base}/api/articulo/{id}/recomendar")).json(&json!({"comment": "recomendado en carga"})),
                            ("subrayar", Some(id)) => c.post(format!("{base}/api/articulo/{id}/subrayados")).json(&json!({"text": format!("fragmento {} de prueba", rng.gen_range(0..50))})),
                            ("fuentes", _) => c.get(format!("{base}/api/fuentes?pagina=1")),
                            ("lectores", _) => c.get(format!("{base}/api/lectores?pagina=1")),
                            ("perfil", _) => c.get(format!("{base}/api/u/{otro}")),
                            ("actividad", _) => c.get(format!("{base}/api/actividad")),
                            ("seguir", _) => c.post(format!("{base}/api/seguir/{otro}")),
                            ("epub", _) => c.get(format!("{base}/api/edicion.epub?tipo=dia")),
                            // sin artículos todavía: se pide la portada para conseguirlos
                            _ => c.get(format!("{base}/api/portada")),
                        };
                        match req.send().await {
                            Ok(r) => {
                                let st = r.status().as_u16();
                                if op == "portada" || art.is_none() {
                                    if let Ok(v) = r.json::<Value>().await {
                                        if let Some(lista) = v["articles"].as_array() {
                                            articulos = lista.iter().filter_map(|a| a["id"].as_i64()).collect();
                                        }
                                    }
                                } else {
                                    let _ = r.bytes().await;
                                }
                                st.to_string()
                            }
                            Err(e) if e.is_timeout() => "timeout".into(),
                            Err(_) => "conexion".into(),
                        }
                    }
                };
                let op_real = if !op.starts_with("grpc_") && art.is_none() && matches!(op, "articulo" | "recomendar" | "subrayar") { "portada" } else { op };
                anotar(&medidas, op_real, codigo, inicio.elapsed().as_secs_f64() * 1000.0);
                tokio::time::sleep(pausa).await;
            }
        }));
    }
    for t in tareas {
        let _ = t.await;
    }
    informe(&medidas, a, usuarios, duracion)
}

async fn grpc_op(cl: &mut LectoresClient<tonic::transport::Channel>, op: &str, token: &str, otro: &str) -> String {
    let mut req = tonic::Request::new(Credencial { token: token.into(), sesion: String::new() });
    req.set_timeout(Duration::from_secs(10));
    let usuario = match cl.autenticar(req).await {
        Ok(u) => u.into_inner(),
        Err(s) => return format!("grpc:{:?}", s.code()),
    };
    let mut p = Peticion { usuario: Some(usuario), ..Default::default() };
    if op == "grpc_perfil" {
        p.parametros.insert("username".into(), otro.into());
    }
    let mut req = tonic::Request::new(p);
    req.set_timeout(Duration::from_secs(10));
    let r = if op == "grpc_perfil" { cl.perfil(req).await } else { cl.portada(req).await };
    match r {
        Ok(_) => "grpc:Ok".into(),
        Err(s) => format!("grpc:{:?}", s.code()),
    }
}

fn percentil(v: &[f64], p: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    let i = ((p / 100.0) * (v.len() as f64 - 1.0)).round() as usize;
    v[i.min(v.len() - 1)]
}

fn informe(m: &Compartidas, a: &Args, usuarios: u64, duracion: Duration) -> anyhow::Result<()> {
    let m = m.lock().unwrap();
    let mut ops = serde_json::Map::new();
    println!("\n{:<14} {:>8} {:>9} {:>9} {:>9}  códigos", "operación", "total", "p50 ms", "p95 ms", "p99 ms");
    let mut total_global = 0;
    for (op, codigos) in &m.codigos {
        let mut lat = m.latencias.get(op).cloned().unwrap_or_default();
        lat.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let total: u64 = codigos.values().sum();
        total_global += total;
        let (p50, p95, p99) = (percentil(&lat, 50.0), percentil(&lat, 95.0), percentil(&lat, 99.0));
        println!("{op:<14} {total:>8} {p50:>9.1} {p95:>9.1} {p99:>9.1}  {codigos:?}");
        ops.insert(op.clone(), json!({"total": total, "codigos": codigos, "p50_ms": p50, "p95_ms": p95, "p99_ms": p99}));
    }
    println!("total: {total_global} peticiones en {}s ({:.1}/s)", duracion.as_secs(), total_global as f64 / duracion.as_secs_f64());
    if let Some(salida) = a.0.get("salida") {
        let doc = json!({"usuarios": usuarios, "duracion_s": duracion.as_secs(), "total": total_global, "operaciones": ops, "fecha": chrono::Utc::now().to_rfc3339()});
        std::fs::write(salida, serde_json::to_string_pretty(&doc)?)?;
        println!("informe guardado en {salida}");
    }
    Ok(())
}

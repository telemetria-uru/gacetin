//! Copia la base SQLite de Gacetín (versión de un solo nodo) a PostgreSQL.
//! Uso: migrar-sqlite <ruta/gacetin.db> [carpeta de avatares]   (DATABASE_URL apunta a Postgres)
//! La base de destino debe estar vacía; las fotos de perfil se copian de <carpeta>/<id>.jpg a la tabla avatares.
use sqlx::{Row, sqlite::SqlitePoolOptions};

/// Tablas en orden de dependencias, con sus columnas: true = entero, false = texto.
const TABLAS: &[(&str, &[(&str, bool)])] = &[
    ("users", &[("id", true), ("username", false), ("display_name", false), ("pw_hash", false), ("salt", false), ("token", false), ("bio", false), ("created", false),
        ("tema", false), ("idioma", false), ("plan", false), ("plan_hasta", false), ("kindle_email", false), ("envio_activo", true), ("envio_hora", true),
        ("envio_tipo", false), ("ultimo_envio", false), ("envio_error", false), ("edicion_amigos", true), ("edicion_ampliada", true), ("palabras_silenciadas", false),
        ("avatar_v", true), ("pdf_email", false), ("pdf_verificado", true), ("pdf_codigo", false), ("pdf_codigo_expira", true), ("pdf_intentos", true),
        ("pdf_activo", true), ("pdf_hora", true), ("pdf_tipo", false), ("pdf_ultimo", false), ("pdf_error", false)]),
    ("sessions", &[("id", false), ("user_id", true), ("created", false)]),
    ("feeds", &[("id", true), ("url", false), ("title", false), ("site_url", false), ("description", false), ("etag", false), ("modified", false), ("last_fetched", false), ("last_error", false)]),
    ("subscriptions", &[("user_id", true), ("feed_id", true), ("created", false), ("ocultar_video", true), ("ocultar_audio", true)]),
    ("articles", &[("id", true), ("feed_id", true), ("guid", false), ("title", false), ("link", false), ("author", false), ("published", false), ("summary", false),
        ("content", false), ("image", false), ("has_video", true), ("has_audio", true)]),
    ("follows", &[("follower_id", true), ("followee_id", true), ("created", false)]),
    ("recommendations", &[("user_id", true), ("article_id", true), ("comment", false), ("created", false)]),
    ("highlights", &[("id", true), ("user_id", true), ("article_id", true), ("text", false), ("note", false), ("source", false), ("created", false)]),
    ("pagos", &[("id", false), ("user_id", true), ("periodo", false), ("monto_centavos", true), ("estado", false), ("tarjeta_ultimos4", false), ("creado", false), ("pagado", false)]),
    ("reads", &[("user_id", true), ("article_id", true), ("created", false)]),
];

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let origen = args.get(1).ok_or_else(|| anyhow::anyhow!("uso: migrar-sqlite <gacetin.db> [carpeta de avatares]"))?;
    let sqlite = SqlitePoolOptions::new().connect(&format!("sqlite://{origen}?mode=ro")).await?;
    let pg = nucleo::db::connect(&std::env::var("DATABASE_URL")?).await?;
    let ya: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM users").fetch_one(&pg).await?;
    anyhow::ensure!(ya == 0, "la base de destino ya tiene {ya} usuarios: usa una vacía");
    let mut tx = pg.begin().await?;
    for (tabla, cols) in TABLAS {
        // columnas que existen en el origen (las bases antiguas pueden no tener las añadidas después)
        let existentes: Vec<String> = sqlx::query(&format!("PRAGMA table_info({tabla})")).fetch_all(&sqlite).await?.iter().map(|r| r.get::<String, _>("name")).collect();
        let cols: Vec<&(&str, bool)> = cols.iter().filter(|(c, _)| existentes.iter().any(|e| e == c)).collect();
        let nombres = cols.iter().map(|(c, _)| *c).collect::<Vec<_>>().join(", ");
        let marcas = (1..=cols.len()).map(|i| format!("${i}")).collect::<Vec<_>>().join(", ");
        let filas = sqlx::query(&format!("SELECT {nombres} FROM {tabla}")).fetch_all(&sqlite).await?;
        let insertar = format!("INSERT INTO {tabla} ({nombres}) VALUES ({marcas})");
        for f in &filas {
            let mut q = sqlx::query(&insertar);
            for (i, (_, entero)) in cols.iter().enumerate() {
                q = if *entero { q.bind(f.try_get::<Option<i64>, _>(i)?) } else { q.bind(f.try_get::<Option<String>, _>(i)?) };
            }
            q.execute(&mut *tx).await?;
        }
        println!("{tabla}: {} filas", filas.len());
    }
    for tabla in ["users", "feeds", "articles", "highlights"] {
        sqlx::query(&format!("SELECT setval(pg_get_serial_sequence('{tabla}', 'id'), COALESCE((SELECT MAX(id) FROM {tabla}), 0) + 1, false)")).execute(&mut *tx).await?;
    }
    if let Some(dir) = args.get(2) {
        let mut n = 0;
        for e in std::fs::read_dir(dir)? {
            let p = e?.path();
            let Some(id) = p.file_stem().and_then(|s| s.to_str()).and_then(|s| s.parse::<i64>().ok()) else { continue };
            let datos = std::fs::read(&p)?;
            sqlx::query("INSERT INTO avatares (user_id, datos) SELECT $1, $2 WHERE EXISTS (SELECT 1 FROM users WHERE id = $1)").bind(id).bind(datos).execute(&mut *tx).await?;
            n += 1;
        }
        println!("avatares: {n}");
    }
    tx.commit().await?;
    println!("migración completa");
    Ok(())
}

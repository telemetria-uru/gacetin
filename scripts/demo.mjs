// Llena Gacetín de lectores de prueba con actividad realista, usando la API como un usuario más.
//
//   API=http://gacetin-api:8080 node scripts/demo.mjs crear <tu_usuario>
//   API=http://gacetin-api:8080 node scripts/demo.mjs borrar        (ver README: se borra por SQL)
//
// Todos los lectores de prueba llevan «(cuenta de prueba)» en la bio.

const API = process.env.API ?? "http://127.0.0.1:8090";
// Tokens de lectores de prueba ya creados ([{username, token}], p. ej. de `sqlite3 -json`), para continuar sin borrar
const EXISTENTES = Object.fromEntries(
  process.env.TOKENS_FILE ? JSON.parse((await import("node:fs")).readFileSync(process.env.TOKENS_FILE, "utf8")).map((u) => [u.username, u.token]) : [],
);
const MARCA = " (cuenta de prueba)";

// Semilla fija: dos ejecuciones dan el mismo resultado
let semilla = 20261123;
const azar = () => ((semilla = (semilla * 1103515245 + 12345) % 2 ** 31) / 2 ** 31);
const elegir = (lista) => lista[Math.floor(azar() * lista.length)];
const algunos = (lista, n) => [...lista].sort(() => azar() - 0.5).slice(0, Math.min(n, lista.length));

const FUENTES = {
  tecno: ["xataka.com", "genbeta.com", "hipertextual.com", "applesfera.com"],
  cine: ["fueradefoco.com.mx", "espinof.com"],
  juegos: ["vidaextra.com"],
  ciencia: ["xatakaciencia.com", "naukas.com", "microsiervos.com"],
  cocina: ["directoalpaladar.com"],
  dev: ["https://simonwillison.net/atom/everything/", "hackaday.com"],
  blogs: ["marcelopcx.me", "kottke.org"],
};

const LECTORES = [
  ["sofia_lee", "Sofía Herrera", "Bibliotecaria de día, lectora de blogs de noche.", ["cine", "ciencia", "blogs"]],
  ["andres_dev", "Andrés Molina", "Backend, café y RSS desde 2009.", ["dev", "tecno", "blogs"]],
  ["camila_cine", "Camila Rojas", "Crítica de cine aficionada. Si hay tráiler, lo comento.", ["cine", "juegos"]],
  ["javi_kindle", "Javier Ortega", "Todo lo leo en e-ink. Subrayo demasiado.", ["ciencia", "blogs", "tecno"]],
  ["valen_cocina", "Valentina Castro", "Recetas, viajes y alguna que otra receta de viaje.", ["cocina", "blogs"]],
  ["mateo_gamer", "Mateo Fuentes", "Jugador de RPGs largos y lector de análisis aún más largos.", ["juegos", "tecno", "cine"]],
  ["lu_ciencia", "Lucía Paredes", "Bióloga. Me encanta cuando la ciencia se explica bien.", ["ciencia", "cocina"]],
  ["diego_retro", "Diego Navarro", "Coleccionista de consolas viejas y teclados ruidosos.", ["juegos", "dev", "tecno"]],
  ["ana_papel", "Ana Beltrán", "Periodista. Echo de menos el periódico de los domingos.", ["blogs", "cine", "ciencia"]],
  ["nico_maker", "Nicolás Vega", "Impresión 3D, Arduino y proyectos a medio terminar.", ["dev", "ciencia"]],
  ["isa_series", "Isabel Romero", "Maratones de series y opiniones no solicitadas.", ["cine", "tecno"]],
  ["pablo_apple", "Pablo Ibáñez", "Uso un iPad para todo menos para lo que debería.", ["tecno", "juegos"]],
  ["marta_viaja", "Marta Cortés", "Escribo desde trenes y aeropuertos.", ["cocina", "blogs", "cine"]],
  ["leo_ia", "Leonardo Ruiz", "Probando modelos de IA para que tú no tengas que hacerlo.", ["dev", "tecno", "ciencia"]],
  ["carla_libros", "Carla Domínguez", "Club de lectura los jueves. Blogs el resto de la semana.", ["blogs", "ciencia", "cocina"]],
  ["tomas_foto", "Tomás Aguilar", "Fotografía analógica y gadgets digitales.", ["tecno", "cine"]],
  ["elena_ux", "Elena Pastor", "Diseñadora. Me fijo en las tipografías antes que en el texto.", ["dev", "blogs", "tecno"]],
  ["ruben_runner", "Rubén Medina", "Corro, cocino y leo sobre lo que como.", ["cocina", "ciencia"]],
  ["paula_anime", "Paula Serrano", "Anime, manga y animación de todas partes.", ["cine", "juegos"]],
  ["hugo_radio", "Hugo Lozano", "Radioaficionado y amante de los podcasts que nadie escucha.", ["ciencia", "dev", "blogs"]],
];

const COMENTARIOS = [
  "Imperdible, léanlo con calma.",
  "Me hizo cambiar de opinión sobre el tema.",
  "Corto y muy bien explicado.",
  "Justo lo que andaba buscando esta semana.",
  "Para guardar y releer el fin de semana.",
  "Lo mejor que leí hoy, sin duda.",
  "No estoy de acuerdo con todo, pero vale la pena.",
  "Mándenselo a quien siempre pregunta por esto.",
  "Qué buena forma de contarlo.",
  "Lo leí en el Kindle de un tirón.",
  "Un clásico instantáneo.",
  "Datos, contexto y cero humo. Así da gusto.",
  "",
  "",
];
const NOTAS = ["", "", "", "Totalmente de acuerdo.", "Esto lo quiero aplicar.", "Buena frase para citar.", "Me lo apunto.", "¡Justo esto!", "Para el club de lectura."];

async function llamar(method, path, { token, cookie, body } = {}) {
  const headers = {};
  if (token) headers.Authorization = `Bearer ${token}`;
  if (cookie) headers.Cookie = cookie;
  if (body) headers["Content-Type"] = "application/json";
  const res = await fetch(API + path, { method, headers, body: body ? JSON.stringify(body) : undefined, redirect: "manual" });
  const text = await res.text();
  let data = {};
  try { data = JSON.parse(text); } catch {}
  return { ok: res.ok, status: res.status, data, cookie: res.headers.get("set-cookie") };
}

async function registrar([username, nombre, bio]) {
  const password = `demo-${Math.round(azar() * 1e9)}-${Date.now()}`;
  let r = await llamar("POST", "/api/auth/registro", { body: { username, display_name: nombre, password } });
  if (!r.ok) {
    // Ya existía (por ejemplo, de una ejecución que se cortó): se continúa con su token si lo tenemos
    if (EXISTENTES[username]) return EXISTENTES[username];
    console.log(`  ${username}: ya existía y no tengo su token, se omite`);
    return null;
  }
  const cookie = r.cookie.split(";")[0];
  const k = await llamar("GET", "/api/kindle", { cookie });
  await llamar("POST", "/api/perfil", { token: k.data.token, body: { display_name: nombre, bio: bio + MARCA } });
  return k.data.token;
}

function frases(html) {
  const texto = html.replace(/<[^>]+>/g, " ").replace(/&[a-z]+;|&#\d+;/g, " ").replace(/\s+/g, " ");
  return texto.split(/(?<=[.!?])\s+/).map((f) => f.trim()).filter((f) => f.length >= 70 && f.length <= 240);
}

async function crear(miUsuario) {
  console.log("Registrando lectores…");
  const tokens = {};
  for (const l of LECTORES) {
    const t = await registrar(l);
    if (t) tokens[l[0]] = t;
  }
  const nombres = Object.keys(tokens);
  if (!nombres.length) return console.log("No se creó ningún lector nuevo.");

  console.log("Suscribiendo a fuentes (descarga los feeds, tarda un poco)…");
  const feedIds = {};
  for (const [username, , , intereses] of LECTORES.filter((l) => tokens[l[0]])) {
    const urls = intereses.flatMap((i) => algunos(FUENTES[i], 2));
    for (const url of urls) {
      const r = await llamar("POST", "/api/fuentes", { token: tokens[username], body: { url } });
      if (r.ok) feedIds[url] = r.data.id;
      else console.log(`  ${url}: ${r.data.detail ?? r.status}`);
    }
    process.stdout.write(".");
  }
  console.log();

  console.log("Siguiéndose entre lectores…");
  for (const u of nombres) {
    for (const otro of algunos(nombres.filter((x) => x !== u), 4 + Math.floor(azar() * 6))) {
      await llamar("POST", `/api/seguir/${otro}`, { token: tokens[u] });
    }
    if (azar() < 0.85) await llamar("POST", `/api/seguir/${miUsuario}`, { token: tokens[u] });
  }

  // Tú sigues a la mayoría (con tu token del Kindle), para que tu portada se llene de actividad
  if (process.env.MI_TOKEN) {
    for (const otro of algunos(nombres, Math.ceil(nombres.length * 0.7))) {
      await llamar("POST", `/api/seguir/${otro}`, { token: process.env.MI_TOKEN });
    }
  }

  console.log("Recomendando y subrayando…");
  // Tu blog también recibe cartas
  const deTuBlog = [];
  for (const titulo of ["Volver a lo simple", "Bienvenidos a mi rincón de internet"]) {
    const r = await llamar("GET", `/api/articulo?titulo=${encodeURIComponent(titulo)}`, { token: tokens[nombres[0]] });
    if (r.ok) deTuBlog.push(r.data.id);
  }
  // Acciones mezcladas para que la actividad se vea natural
  const acciones = [];
  for (const u of nombres) {
    const portada = await llamar("GET", "/api/portada", { token: tokens[u] });
    const articulos = portada.data.articles ?? [];
    for (const a of algunos(articulos, 3 + Math.floor(azar() * 5))) acciones.push(["rec", u, a.id]);
    for (const a of algunos(articulos, 3 + Math.floor(azar() * 6))) acciones.push(["sub", u, a.id]);
    for (const id of deTuBlog) {
      if (azar() < 0.45) acciones.push(["rec", u, id]);
      if (azar() < 0.4) acciones.push(["sub", u, id]);
    }
  }
  let recs = 0, subs = 0;
  for (const [tipo, u, id] of acciones.sort(() => azar() - 0.5)) {
    if (tipo === "rec") {
      const r = await llamar("POST", `/api/articulo/${id}/recomendar`, { token: tokens[u], body: { comment: elegir(COMENTARIOS) } });
      if (r.ok) recs++;
    } else {
      const art = await llamar("GET", `/api/articulo/${id}`, { token: tokens[u] });
      const opciones = frases(art.data.article?.html ?? "");
      if (!opciones.length) continue;
      const r = await llamar("POST", `/api/articulo/${id}/subrayados`, { token: tokens[u], body: { text: elegir(opciones), note: elegir(NOTAS) } });
      if (r.ok) subs++;
    }
  }
  console.log(`Listo: ${nombres.length} lectores, ${Object.keys(feedIds).length} fuentes, ${recs} recomendaciones, ${subs} subrayados.`);
}

const [cmd, arg] = process.argv.slice(2);
if (cmd === "crear" && arg) await crear(arg);
else console.log("Uso: node scripts/demo.mjs crear <tu_usuario>");

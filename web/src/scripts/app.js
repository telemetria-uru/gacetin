// Utilidades comunes de la web. Con el enrutador de Astro (ClientRouter) este módulo se carga
// UNA vez: todo se maneja con delegación en `document` y se reacciona a cada página con
// «astro:page-load» en lugar de DOMContentLoaded.
import { navigate } from "astro:transitions/client";

document.documentElement.classList.add("js");

/** Ejecuta `fn` en cuanto el HTML está listo y en cada navegación del enrutador.
 *  `astro:page-load` en la carga inicial espera al evento `load` de la ventana, que no llega mientras
 *  haya una imagen lenta o colgada: por eso no se depende solo de él. `fn` debe poder repetirse sin efectos. */
function alCargar(fn) {
  document.addEventListener("astro:page-load", fn);
  if (document.readyState !== "loading") fn();
  else document.addEventListener("DOMContentLoaded", fn, { once: true });
}
// El enrutador de Astro sustituye TODOS los atributos de <html> al navegar: se vuelve a poner «js»
document.addEventListener("astro:after-swap", () => {
  document.documentElement.classList.add("js");
  aplicarPreferencias();
});

// Preferencias de este dispositivo (modo claro/oscuro y tamaño del texto), guardadas en el navegador
const PREFS = { modo: ["auto", "claro", "oscuro"], texto: ["normal", "grande", "muygrande"] };
function preferencia(clave) {
  try {
    const v = localStorage.getItem(`mb-${clave}`);
    return PREFS[clave].includes(v) ? v : PREFS[clave][0];
  } catch {
    return PREFS[clave][0];
  }
}
function aplicarPreferencias() {
  const h = document.documentElement;
  for (const clave of Object.keys(PREFS)) {
    const v = preferencia(clave);
    if (v === PREFS[clave][0]) delete h.dataset[clave];
    else h.dataset[clave] = v;
  }
}
aplicarPreferencias();

async function api(method, path, body) {
  const res = await fetch(path, {
    method,
    headers: body ? { "Content-Type": "application/json" } : {},
    body: body ? JSON.stringify(body) : undefined,
  });
  let data = {};
  try {
    data = await res.json();
  } catch {}
  if (!res.ok) throw new Error(data.detail || `Error ${res.status}`);
  return data;
}

/** Texto del navegador en el idioma de la página (los deja Base.astro en #textos-js). */
function tx(clave, vars = {}) {
  let textos = {};
  try {
    textos = JSON.parse(document.getElementById("textos-js")?.textContent || "{}");
  } catch {}
  return (textos[clave] ?? clave).replace(/\{(\w+)\}/g, (_, k) => String(vars[k] ?? ""));
}

function aviso(texto) {
  const p = document.createElement("p");
  p.className = "aviso-flotante";
  p.setAttribute("role", "status");
  p.textContent = texto;
  document.body.append(p);
  setTimeout(() => p.remove(), 2600);
}

/** Vuelve a pedir la página actual sin recargarla (el enrutador cambia solo el contenido). */
const refrescar = () => navigate(location.pathname + location.search, { history: "replace" });

window.gacetin = { api, aviso, refrescar, tx };

// Imágenes: se muestran cuando están completas (fundido), no mientras se pintan
function vigilarImagenes() {
  for (const img of document.querySelectorAll(":is(.principal, .nota, .cuerpo) img:not(.cargada)")) {
    const lista = () => img.classList.add("cargada");
    if (img.complete && img.naturalWidth) lista();
    else {
      img.addEventListener("load", lista, { once: true });
      img.addEventListener("error", lista, { once: true });
    }
  }
}
alCargar(vigilarImagenes);

// Ninguna página se muestra a medias: mientras termina de cargar se ve su esqueleto (lo decide el CSS con :has
// a partir de <main data-espera-imagenes>) y cuando todo está listo aparece completa de una vez.
// «Todo listo» = fuentes + imágenes importantes (en la portada, las 9 primeras; en un artículo, las 3 primeras)
// + las mejoras del texto ya aplicadas (subrayados, letra capital, pies de foto). Máximo 7 s.
function esperarHasta(condicion, limiteMs) {
  return new Promise((resolver) => {
    const fin = Date.now() + limiteMs;
    const mirar = () => (condicion() || Date.now() > fin ? resolver() : requestAnimationFrame(mirar));
    mirar();
  });
}

function esperarContenido() {
  const raiz = document.querySelector("main[data-espera-imagenes]");
  if (!raiz || raiz.dataset.revelado || raiz.dataset.esperando) return;
  raiz.dataset.esperando = "1";
  // Artículo: las primeras imágenes del texto se cargan ya y se esperan (el resto, al hacer scroll)
  [...raiz.querySelectorAll("#cuerpo img")].slice(0, 3).forEach((img) => {
    img.loading = "eager";
    img.dataset.espera = "";
  });
  const listas = [...raiz.querySelectorAll("img[data-espera]")].map(
    (img) =>
      new Promise((resolver) => {
        if (img.complete) return resolver();
        img.addEventListener("load", resolver, { once: true });
        img.addEventListener("error", resolver, { once: true });
      }),
  );
  const fuentes = document.fonts?.ready ?? Promise.resolve();
  const cuerpo = document.getElementById("cuerpo");
  const preparado = Promise.all([...listas, fuentes])
    // las mejoras del texto (subrayar.js) marcan #cuerpo cuando terminan; después, dos cuadros para pintar
    .then(() => esperarHasta(() => !cuerpo || cuerpo.dataset.subrayarOk, 3000))
    .then(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  Promise.race([preparado, new Promise((r) => setTimeout(r, 7000))]).then(() => {
    raiz.dataset.revelado = "1";
  });
}

// Pies de foto: un párrafo corto justo después de una imagen («Imagen: Fotosíntesis») se centra bajo ella.
alCargar(() => {
  const cuerpo = document.getElementById("cuerpo");
  if (!cuerpo) return;
  for (const el of cuerpo.children) {
    const solaImagen =
      el.tagName === "FIGURE" ||
      (el.tagName === "P" && el.textContent.trim() === "" && el.querySelector("img") && el.children.length === 1);
    const sig = el.nextElementSibling;
    if (!solaImagen || !sig || sig.tagName !== "P" || sig.querySelector("img")) continue;
    const largo = sig.textContent.trim().length;
    if (largo > 0 && largo <= 160) sig.classList.add("pie-de-foto");
  }
});

// Letra capital: solo si el primer párrafo es de texto corrido y lo bastante largo.
// En un párrafo corto («En esta nota:») la letra alta se saldría y desordenaría lo que sigue.
alCargar(() => {
  // El primer elemento CON TEXTO del artículo (se saltan imágenes y figuras de portada) debe ser un párrafo
  const primero = [...(document.getElementById("cuerpo")?.children ?? [])].find((el) => el.textContent.trim().length > 0);
  if (!primero || primero.tagName !== "P" || primero.classList.contains("con-capitular")) return;
  const solo = primero.children.length === 1 && primero.firstElementChild.matches("strong, b") && primero.textContent.trim() === primero.firstElementChild.textContent.trim();
  if (primero.textContent.trim().length >= 220 && !solo) primero.classList.add("con-capitular");
});

// Cascada: alternativa para navegadores sin sibling-index()
alCargar(() => {
  if (CSS.supports("animation-delay: calc(sibling-index() * 0.1s)")) return;
  for (const lista of document.querySelectorAll(".cascada")) {
    [...lista.children].forEach((el, i) => el.style.setProperty("--sibling-index", Math.min(i + 1, 14)));
  }
});

// Acciones declarativas: <button data-api="POST /api/..." data-ok="Hecho" data-recargar data-confirmar="¿Seguro?">
document.addEventListener("click", async (e) => {
  const b = e.target.closest("[data-api]");
  if (!b) return;
  e.preventDefault();
  if (b.dataset.confirmar && !confirm(b.dataset.confirmar)) return;
  const [method, path] = b.dataset.api.split(" ");
  b.disabled = true;
  try {
    const r = await api(method, path, b.dataset.body ? JSON.parse(b.dataset.body) : undefined);
    // Pago: la API devuelve la dirección de la página de pago y se sale de la página (no se vuelve a habilitar el botón)
    if ("redirigir" in b.dataset && r.url) {
      location.href = r.url;
      return;
    }
    if (b.dataset.ok) aviso(b.dataset.ok);
    if ("recargar" in b.dataset) await refrescar();
  } catch (err) {
    aviso(err.message);
  } finally {
    b.disabled = false;
  }
});

// ---- Importar fuentes en bloque (TXT, CSV u OPML) ----
// Se extraen las direcciones en el navegador; la API las descarga y suscribe (4 a la vez).
const DIRECCION = /^(https?:\/\/)?([\w-]+\.)+[a-z]{2,}(\/\S*)?$/i;

function direccionesDe(texto) {
  const t = texto.trim();
  if (/<opml[\s>]/i.test(t)) {
    const doc = new DOMParser().parseFromString(t, "text/xml");
    return [...doc.querySelectorAll("outline[xmlUrl], outline[xmlurl]")].map((o) => o.getAttribute("xmlUrl") ?? o.getAttribute("xmlurl"));
  }
  // TXT o CSV: cada línea o celda; se quitan comillas y se ignora lo que no parezca una dirección (cabeceras, títulos…)
  return t
    .split(/[\r\n,;\t]+/)
    .map((c) => c.trim().replace(/^["']|["']$/g, ""))
    .filter((c) => DIRECCION.test(c));
}

async function listaImportar(form) {
  const archivo = form.archivo.files[0];
  return archivo ? [...new Set(direccionesDe(await archivo.text()))].slice(0, 100) : [];
}

// Ajustes: tema e idioma se guardan al elegirlos y la página se vuelve a pedir ya con el cambio
document.addEventListener("change", async (e) => {
  const form = e.target.closest("#elegir-tema, #elegir-idioma");
  if (!form) return;
  const cuerpo = form.id === "elegir-tema" ? { tema: e.target.value } : { idioma: e.target.value };
  try {
    await api("POST", "/api/ajustes", cuerpo);
    await refrescar();
  } catch (err) {
    aviso(err.message);
  }
});

document.addEventListener("change", async (e) => {
  const form = e.target.closest("#importar-fuentes");
  if (!form) return;
  const urls = await listaImportar(form);
  const nombre = form.archivo.files[0]?.name ?? "";
  form.querySelector("#importar-cuenta").textContent = urls.length
    ? `${nombre}: ${urls.length === 1 ? tx("seImportaUna") : tx("seImportaran", { n: urls.length })}${urls.length === 100 ? tx("maximo") : ""}`
    : `${nombre}: ${tx("sinDirecciones")}`;
  form.querySelector("button[type=submit]").hidden = urls.length === 0;
  form.querySelector("#importar-resultados").replaceChildren();
});

// Formularios de la web (antes eran scripts sueltos en cada página)
document.addEventListener("submit", async (e) => {
  const form = e.target;

  // Recomendar un artículo: el sello cae como un golpe de tampón
  if (form.matches("form[data-recomendar]")) {
    e.preventDefault();
    const id = document.getElementById("tu-voz").dataset.articulo;
    const boton = form.querySelector("button");
    boton.disabled = true;
    try {
      await api("POST", `/api/articulo/${id}/recomendar`, { comment: form.comment.value });
      const sello = document.createElement("span");
      sello.className = "sello golpe";
      sello.textContent = form.dataset.sello || "✓";
      document.getElementById("tu-voz-titulo").replaceChildren(sello);
      setTimeout(refrescar, 650);
    } catch (err) {
      aviso(err.message);
      boton.disabled = false;
    }
    return;
  }

  // Añadir una fuente
  if (form.id === "nueva-fuente") {
    e.preventDefault();
    const boton = form.querySelector("button");
    boton.disabled = true;
    const textoBoton = boton.textContent;
    boton.textContent = tx("buscandoFeed");
    try {
      const r = await api("POST", "/api/fuentes", { url: form.url.value });
      aviso(tx("suscritoA", { x: r.title }));
      await refrescar();
    } catch (err) {
      aviso(err.message);
      boton.disabled = false;
      boton.textContent = textoBoton;
    }
    return;
  }

  // Importar en bloque
  if (form.id === "importar-fuentes") {
    e.preventDefault();
    const urls = await listaImportar(form);
    if (!urls.length) return;
    const boton = form.querySelector("button[type=submit]");
    const lista = form.querySelector("#importar-resultados");
    boton.disabled = true;
    const textoImportar = boton.textContent;
    boton.textContent = tx("importando", { n: urls.length });
    lista.replaceChildren();
    try {
      const r = await api("POST", "/api/fuentes/importar", { urls });
      for (const x of r.resultados) {
        const li = document.createElement("li");
        li.className = x.ok ? "ok" : "fallo";
        li.textContent = x.ok ? `✓ ${x.title}` : `✗ ${x.url} — ${x.error}`;
        lista.append(li);
      }
      aviso(tx("importadas", { a: r.importadas, b: urls.length }));
      boton.textContent = textoImportar;
      boton.disabled = false;
      // Las fichas de «Mis fuentes» se actualizan sin perder el resultado de la importación
      if (r.importadas) setTimeout(refrescar, 2500);
    } catch (err) {
      aviso(err.message);
      boton.textContent = textoImportar;
      boton.disabled = false;
    }
    return;
  }

  // Filtros de una fuente
  if (form.matches("form[data-filtros]")) {
    e.preventDefault();
    try {
      await api("POST", `/api/fuentes/${form.dataset.filtros}/filtros`, { video: form.video.checked, audio: form.audio.checked });
      aviso(tx("filtrosGuardados"));
      form.closest("details").open = false;
    } catch (err) {
      aviso(err.message);
    }
    return;
  }

  // (los ajustes se guardan al cambiar, no con «enviar»)
  if (form.id === "elegir-tema" || form.id === "elegir-idioma") {
    e.preventDefault();
    return;
  }

  // Palabras silenciadas (plan Pro)
  if (form.id === "form-palabras") {
    e.preventDefault();
    try {
      await api("POST", "/api/ajustes", { palabras_silenciadas: form.palabras.value });
      aviso(form.dataset.ok);
      await refrescar();
    } catch (err) {
      aviso(err.message);
    }
    return;
  }

  // Pasarela de pago simulada
  if (form.id === "form-pago") {
    e.preventDefault();
    const boton = form.querySelector("button[type=submit]");
    boton.disabled = true;
    aviso(form.dataset.procesando);
    try {
      await api("POST", `/api/plan/pago/${form.dataset.pago}/confirmar`, {
        numero: form.numero.value,
        vence: form.vence.value,
        cvc: form.cvc.value,
      });
      location.href = "/ajustes?plan=ok";
    } catch (err) {
      aviso(err.message);
      boton.disabled = false;
    }
    return;
  }

  // Envío automático al Kindle (plan Pro)
  if (form.id === "form-envio") {
    e.preventDefault();
    try {
      await api("POST", "/api/envio", {
        email: form.email.value,
        activo: form.activo.checked,
        hora: Number(form.hora.value),
        tipo: form.tipo.value,
      });
      aviso(form.dataset.ok);
      await refrescar();
    } catch (err) {
      aviso(err.message);
    }
    return;
  }

  // PDF por correo: pedir el código, confirmarlo y guardar el envío (plan Plus)
  if (["form-pdf-correo", "form-pdf-codigo", "form-pdf"].includes(form.id)) {
    e.preventDefault();
    const boton = e.submitter;
    if (boton) boton.disabled = true;
    try {
      if (form.id === "form-pdf-correo") await api("POST", "/api/pdf/correo", { email: form.elements.email.value });
      else if (form.id === "form-pdf-codigo") await api("POST", "/api/pdf/confirmar", { codigo: form.elements.codigo.value });
      else await api("POST", "/api/pdf", { activo: form.elements.activo.checked, hora: Number(form.elements.hora.value), tipo: form.elements.tipo.value });
      aviso(form.dataset.ok);
      await refrescar();
    } catch (err) {
      aviso(err.message);
    } finally {
      if (boton) boton.disabled = false;
    }
    return;
  }

  // Editar mi perfil
  if (form.id === "editar-perfil") {
    e.preventDefault();
    try {
      await api("POST", "/api/perfil", { display_name: form.display_name.value, bio: form.bio.value });
      aviso(tx("perfilGuardado"));
      form.closest("dialog")?.close();
      await refrescar();
    } catch (err) {
      aviso(err.message);
    }
  }
});

// ---- Retratos: si un lector no tiene foto (404), se quita la <img> y quedan sus iniciales ----
document.addEventListener("error", (e) => {
  const img = e.target;
  if (img instanceof HTMLImageElement && img.parentElement?.classList.contains("retrato")) img.remove();
}, true);

function pintarAvatar(url) {
  document.querySelectorAll("[data-avatar]").forEach((el) => {
    // Solo los retratos del propio perfil (el diálogo existe solo en mi perfil)
    if (!el.closest(".columnista, .dialogo-perfil")) return;
    el.querySelector("img")?.remove();
    if (url) el.append(Object.assign(document.createElement("img"), { src: url, alt: "", width: 256, height: 256 }));
  });
  const quitar = document.getElementById("quitar-foto");
  if (quitar) quitar.hidden = !url;
}

// ---- Encuadre de la foto: arrastrar para mover, deslizador para acercar; se recorta a 512×512 ----
const encuadre = { bmp: null, url: "", x: 0, y: 0, base: 1, zoom: 1, lado: 0 };

function encuadreLimitar() {
  const e = encuadre, esc = e.base * e.zoom;
  const w = e.bmp.width * esc, h = e.bmp.height * esc;
  e.x = Math.min(0, Math.max(e.lado - w, e.x));
  e.y = Math.min(0, Math.max(e.lado - h, e.y));
}

function encuadrePintar() {
  const img = document.getElementById("encuadre-img");
  if (!img || !encuadre.bmp) return;
  encuadreLimitar();
  img.style.transform = `translate(${encuadre.x}px, ${encuadre.y}px) scale(${encuadre.base * encuadre.zoom})`;
}

function encuadreZoom(nuevo) {
  const e = encuadre, antes = e.base * e.zoom;
  e.zoom = Math.min(4, Math.max(1, nuevo));
  const despues = e.base * e.zoom, c = e.lado / 2;
  // Acercar alrededor del centro del círculo
  e.x = c - ((c - e.x) / antes) * despues;
  e.y = c - ((c - e.y) / antes) * despues;
  const rango = document.getElementById("encuadre-zoom");
  if (rango) rango.value = String(e.zoom);
  encuadrePintar();
}

function encuadreCerrar() {
  document.getElementById("encuadre").hidden = true;
  if (encuadre.url) URL.revokeObjectURL(encuadre.url);
  encuadre.bmp?.close?.();
  Object.assign(encuadre, { bmp: null, url: "" });
}

async function encuadreAbrir(archivo) {
  const caja = document.getElementById("encuadre"), marco = document.getElementById("encuadre-marco");
  const img = document.getElementById("encuadre-img");
  encuadre.bmp = await createImageBitmap(archivo);
  encuadre.url = URL.createObjectURL(archivo);
  img.src = encuadre.url;
  img.style.inlineSize = `${encuadre.bmp.width}px`;
  img.style.blockSize = `${encuadre.bmp.height}px`;
  caja.hidden = false;
  encuadre.lado = marco.clientWidth;
  encuadre.base = encuadre.lado / Math.min(encuadre.bmp.width, encuadre.bmp.height);
  encuadre.zoom = 1;
  encuadre.x = (encuadre.lado - encuadre.bmp.width * encuadre.base) / 2;
  encuadre.y = (encuadre.lado - encuadre.bmp.height * encuadre.base) / 2;
  document.getElementById("encuadre-zoom").value = "1";
  encuadrePintar();
  marco.focus();
}

async function encuadreRecortar(lado = 512) {
  const e = encuadre, esc = e.base * e.zoom;
  const lienzo = new OffscreenCanvas(lado, lado);
  lienzo.getContext("2d").drawImage(e.bmp, -e.x / esc, -e.y / esc, e.lado / esc, e.lado / esc, 0, 0, lado, lado);
  return lienzo.convertToBlob({ type: "image/jpeg", quality: 0.9 });
}

document.addEventListener("change", async (e) => {
  const input = e.target;
  if (!(input instanceof HTMLInputElement) || input.id !== "input-foto" || !input.files?.[0]) return;
  try {
    await encuadreAbrir(input.files[0]);
  } catch {
    aviso(tx("fotoNoValida"));
  } finally {
    input.value = "";
  }
});

document.addEventListener("input", (e) => {
  if (e.target?.id === "encuadre-zoom") encuadreZoom(Number(e.target.value));
});

// Arrastrar con ratón, dedo o lápiz
let arrastre = null;
document.addEventListener("pointerdown", (e) => {
  const marco = e.target.closest?.("#encuadre-marco");
  if (!marco || !encuadre.bmp) return;
  marco.setPointerCapture(e.pointerId);
  arrastre = { px: e.clientX, py: e.clientY, x: encuadre.x, y: encuadre.y };
});
document.addEventListener("pointermove", (e) => {
  if (!arrastre) return;
  encuadre.x = arrastre.x + (e.clientX - arrastre.px);
  encuadre.y = arrastre.y + (e.clientY - arrastre.py);
  encuadrePintar();
});
document.addEventListener("pointerup", () => (arrastre = null));
document.addEventListener("pointercancel", () => (arrastre = null));

// Teclado: flechas mueven, + y − acercan
document.addEventListener("keydown", (e) => {
  if (e.target?.id !== "encuadre-marco" || !encuadre.bmp) return;
  const paso = e.shiftKey ? 30 : 8;
  const mov = { ArrowLeft: [paso, 0], ArrowRight: [-paso, 0], ArrowUp: [0, paso], ArrowDown: [0, -paso] }[e.key];
  if (mov) {
    encuadre.x += mov[0];
    encuadre.y += mov[1];
    encuadrePintar();
  } else if (e.key === "+" || e.key === "=") encuadreZoom(encuadre.zoom + 0.1);
  else if (e.key === "-" || e.key === "−") encuadreZoom(encuadre.zoom - 0.1);
  else return;
  e.preventDefault();
});

document.addEventListener("click", async (e) => {
  if (e.target.closest?.("#encuadre-cancelar")) {
    encuadreCerrar();
    return;
  }
  if (!e.target.closest?.("#encuadre-usar") || !encuadre.bmp) return;
  const cajas = document.querySelectorAll(".columnista [data-avatar], .dialogo-perfil [data-avatar]");
  cajas.forEach((c) => c.setAttribute("aria-busy", "true"));
  aviso(tx("fotoSubiendo"));
  try {
    const jpeg = await encuadreRecortar();
    const res = await fetch("/api/perfil/foto", { method: "POST", headers: { "Content-Type": "image/jpeg" }, body: jpeg });
    const data = await res.json().catch(() => ({}));
    if (!res.ok) throw new Error(data.detail || `Error ${res.status}`);
    encuadreCerrar();
    pintarAvatar(data.avatar);
    aviso(tx("fotoGuardada"));
  } catch (err) {
    aviso(err.message);
  } finally {
    cajas.forEach((c) => c.removeAttribute("aria-busy"));
  }
});

// Cerrar el diálogo descarta un encuadre a medias
document.addEventListener("close", (e) => {
  if (e.target?.id === "dialogo-perfil" && encuadre.bmp) encuadreCerrar();
}, true);

document.addEventListener("click", async (e) => {
  if (!e.target.closest?.("#quitar-foto")) return;
  try {
    await api("DELETE", "/api/perfil/foto");
    pintarAvatar(null);
    aviso(tx("fotoQuitada"));
  } catch (err) {
    aviso(err.message);
  }
});

// Sin Invoker Commands (navegadores antiguos): abrir y cerrar el diálogo con clic
if (!("commandForElement" in HTMLButtonElement.prototype)) {
  document.addEventListener("click", (e) => {
    const b = e.target.closest?.("button[command][commandfor]");
    const d = b && document.getElementById(b.getAttribute("commandfor"));
    if (!(d instanceof HTMLDialogElement)) return;
    if (b.getAttribute("command") === "show-modal") d.showModal();
    else if (b.getAttribute("command") === "close") d.close();
  });
}

// Se registra el último: así las demás mejoras del texto ya se han aplicado cuando empieza a esperar
alCargar(esperarContenido);


// ---- Ajustes: preferencias del dispositivo, edición con amigos y sección activa de la barra lateral ----
document.addEventListener("change", async (e) => {
  const radio = e.target.closest("input[data-pref]");
  if (radio) {
    try {
      localStorage.setItem(`mb-${radio.dataset.pref}`, radio.value);
    } catch {}
    aplicarPreferencias();
    return;
  }
  const ajusteBool = { "edicion-amigos": "edicion_amigos", "edicion-ampliada": "edicion_ampliada" }[e.target.id];
  if (ajusteBool) {
    try {
      await api("POST", "/api/ajustes", { [ajusteBool]: e.target.checked });
      aviso(e.target.dataset.ok);
    } catch (err) {
      e.target.checked = !e.target.checked;
      aviso(err.message);
    }
  }
});

alCargar(() => {
  for (const r of document.querySelectorAll("input[data-pref]")) r.checked = r.value === preferencia(r.dataset.pref);
  const nav = document.querySelector(".ajustes-nav");
  if (!nav || nav.dataset.vigilado) return;
  nav.dataset.vigilado = "1";
  const enlaces = new Map([...nav.querySelectorAll("a")].map((a) => [a.getAttribute("href").slice(1), a]));
  const marcar = (id) => {
    for (const [k, a] of enlaces) a.toggleAttribute("aria-current", false) || (k === id && a.setAttribute("aria-current", "location"));
  };
  const visibles = new Set();
  const obs = new IntersectionObserver(
    (entradas) => {
      for (const en of entradas) en.isIntersecting ? visibles.add(en.target.id) : visibles.delete(en.target.id);
      const primera = [...enlaces.keys()].find((id) => visibles.has(id));
      if (primera) marcar(primera);
    },
    { rootMargin: "0px 0px -60% 0px" },
  );
  for (const id of enlaces.keys()) {
    const sec = document.getElementById(id);
    if (sec) obs.observe(sec);
  }
  marcar(enlaces.keys().next().value);
});

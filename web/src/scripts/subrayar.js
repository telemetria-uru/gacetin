// Subrayar seleccionando texto: aparece una barra flotante junto a la selección.
// Los subrayados se marcan dentro del texto con <mark> (son contenido con significado,
// no solo decoración), los tuyos rellenos y los de otros lectores subrayados.
function iniciar(signal) {
  const cuerpo = document.getElementById("cuerpo");
  const barra = document.getElementById("barra-subrayado");
  if (!cuerpo || !barra || cuerpo.dataset.subrayarOk) return;
  cuerpo.dataset.subrayarOk = "1"; // este artículo ya está iniciado (el arranque puede llamarse dos veces)

  const articulo = cuerpo.dataset.articulo;
  const acciones = barra.querySelector(".barra-acciones");
  const formNota = barra.querySelector(".barra-nota");
  const inputNota = formNota.querySelector("input");
  const estado = barra.querySelector(".barra-estado");
  const lista = document.getElementById("lista-frases");
  const sinFrases = document.getElementById("sin-frases");
  const tienePopover = Object.hasOwn(HTMLElement.prototype, "popover");

  let rango = null;   // copia de la selección (la selección se pierde al escribir la nota)
  let texto = "";
  let abierta = false;

  const normalizar = (s) => s.replace(/\s+/g, " ").trim();

  // ---------- marcar texto dentro del artículo ----------

  // Texto del artículo SIN espacios y, para cada carácter, su nodo y posición reales.
  // Se compara sin espacios porque el HTML, la selección y el Kindle no coinciden en dónde los ponen
  // (entre etiquetas, saltos de párrafo…).
  function indice() {
    const mapa = [];
    let plano = "";
    const walker = document.createTreeWalker(cuerpo, NodeFilter.SHOW_TEXT);
    for (let nodo = walker.nextNode(); nodo; nodo = walker.nextNode()) {
      const t = nodo.data;
      for (let i = 0; i < t.length; i++) {
        if (/\s/.test(t[i])) continue;
        plano += t[i];
        mapa.push([nodo, i]);
      }
    }
    return { plano, mapa };
  }

  function marcar(frase, clase, titulo, animar) {
    const buscada = frase.replace(/\s+/g, "");
    if (buscada.length < 3) return false;
    const { plano, mapa } = indice();
    const inicio = plano.indexOf(buscada);
    if (inicio < 0) return false;
    const fin = inicio + buscada.length - 1;

    // Trozos por nodo de texto: [nodo, desde, hasta)
    const trozos = [];
    for (let k = inicio; k <= fin; k++) {
      const [nodo, pos] = mapa[k];
      const ultimo = trozos.at(-1);
      if (ultimo && ultimo[0] === nodo) ultimo[2] = pos + 1;
      else trozos.push([nodo, pos, pos + 1]);
    }
    // De atrás hacia adelante para no mover las posiciones pendientes
    for (const [nodo, desde, hasta] of trozos.reverse()) {
      if (nodo.parentElement.closest("mark")) continue;
      const medio = nodo.splitText(desde);
      medio.splitText(hasta - desde);
      const mark = document.createElement("mark");
      mark.className = clase + (animar ? " recien" : "");
      if (titulo) mark.title = titulo;
      medio.replaceWith(mark);
      mark.append(medio);
    }
    return true;
  }

  try {
    const datos = JSON.parse(document.getElementById("datos-subrayados").textContent);
    // Primero los de otros lectores, después los tuyos (los tuyos se ven por encima)
    for (const h of datos.filter((d) => !d.mine)) marcar(h.text, "marca-otro", window.gacetin.tx("subrayadoPor", { x: h.name }));
    for (const h of datos.filter((d) => d.mine)) marcar(h.text, "marca-mia", window.gacetin.tx("tuSubrayado"));
  } catch {
    /* sin datos: el artículo se lee igual */
  }

  // ---------- barra flotante ----------

  function mostrar() {
    if (tienePopover) {
      if (!barra.matches(":popover-open")) barra.showPopover();
    } else {
      barra.style.display = "block";
    }
    abierta = true;
    colocar();
  }

  function ocultar() {
    if (!abierta) return;
    if (tienePopover) {
      if (barra.matches(":popover-open")) barra.hidePopover();
    } else {
      barra.style.display = "none";
    }
    abierta = false;
    formNota.hidden = true;
    acciones.hidden = false;
    estado.textContent = "";
    inputNota.value = "";
  }

  // La selección no es un elemento, así que no se puede anclar con CSS: se coloca desde su rectángulo.
  function colocar() {
    if (!abierta || !rango) return;
    const r = rango.getBoundingClientRect();
    const ancho = barra.offsetWidth;
    const alto = barra.offsetHeight;
    const margen = 10;
    let top = r.top - alto - margen;
    if (top < 8 || matchMedia("(pointer: coarse)").matches) top = r.bottom + margen; // en móvil, debajo (arriba sale el menú del sistema)
    top = Math.min(top, innerHeight - alto - 8);
    const left = Math.min(Math.max(r.left + r.width / 2 - ancho / 2, 8), innerWidth - ancho - 8);
    barra.style.top = `${Math.round(top)}px`;
    barra.style.left = `${Math.round(left)}px`;
  }

  let espera;
  document.addEventListener("selectionchange", () => {
    clearTimeout(espera);
    espera = setTimeout(() => {
      if (barra.contains(document.activeElement)) return; // escribiendo la nota
      const sel = getSelection();
      if (!sel.rangeCount || sel.isCollapsed) return ocultar();
      const r = sel.getRangeAt(0);
      if (!cuerpo.contains(r.commonAncestorContainer)) return ocultar();
      const t = normalizar(sel.toString());
      if (t.length < 3) return ocultar();
      rango = r.cloneRange();
      texto = t;
      formNota.hidden = true;
      acciones.hidden = false;
      estado.textContent = "";
      mostrar();
    }, 180);
  }, { signal });

  // Pulsar un botón de la barra no debe borrar la selección
  barra.addEventListener("pointerdown", (e) => {
    if (e.target.closest("button")) e.preventDefault();
  });

  addEventListener("scroll", colocar, { passive: true, signal });
  addEventListener("resize", colocar, { signal });
  document.addEventListener("keydown", (e) => {
    if (e.key === "Escape" && abierta) ocultar();
  }, { signal });
  // Al salir de la página: cerrar la barra
  signal.addEventListener("abort", ocultar);

  acciones.addEventListener("click", (e) => {
    const boton = e.target.closest("button");
    if (!boton) return;
    if (boton.dataset.accion === "subrayar") guardar("");
    if (boton.dataset.accion === "nota") {
      acciones.hidden = true;
      formNota.hidden = false;
      colocar();
      inputNota.focus();
    }
  });

  formNota.addEventListener("submit", (e) => {
    e.preventDefault();
    guardar(inputNota.value);
  });

  async function guardar(nota) {
    if (!texto) return;
    estado.textContent = window.gacetin.tx("guardando");
    acciones.hidden = true;
    formNota.hidden = true;
    colocar();
    try {
      const res = await fetch(`/api/articulo/${articulo}/subrayados`, {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ text: texto, note: nota }),
      });
      if (!res.ok) throw new Error(res.status);
      const h = await res.json();
      getSelection().removeAllRanges();
      marcar(h.text, "marca-mia", window.gacetin.tx("tuSubrayado"), true);
      añadirALista(h);
      estado.textContent = window.gacetin.tx("subrayadoOk");
      setTimeout(ocultar, 900);
    } catch {
      estado.textContent = window.gacetin.tx("errorGuardar");
      acciones.hidden = false;
    }
  }

  function añadirALista(h) {
    if (!lista) return;
    const carta = document.createElement("article");
    carta.className = "carta-d recien";
    const h3 = document.createElement("h3");
    const enlace = document.createElement("a");
    enlace.href = `/u/${encodeURIComponent(h.username)}`;
    enlace.textContent = h.name; // textContent: nunca HTML
    h3.append(enlace);
    const p = document.createElement("p");
    p.className = "carta-texto";
    const mark = document.createElement("mark");
    mark.textContent = `“${h.text}”`;
    p.append(`${lista.dataset.subrayo ?? ""} `, mark);
    carta.append(h3, p);
    if (h.note) {
      const n = document.createElement("p");
      n.className = "carta-nota";
      n.textContent = `${lista.dataset.nota ?? ""} ${h.note}`;
      carta.append(n);
    }
    const tuya = document.getElementById("tu-voz");
    lista.insertBefore(carta, tuya);
    if (sinFrases) sinFrases.hidden = true;
  }
}

// Con el enrutador de Astro la página no se recarga: se inicia en cada página de artículo
// y se sueltan las escuchas al salir (si no, se acumularían).
let control = null;
const arrancar = () => {
  const cuerpo = document.getElementById("cuerpo");
  if (!cuerpo || cuerpo.dataset.subrayarOk) return;
  control?.abort();
  control = new AbortController();
  iniciar(control.signal);
};
document.addEventListener("astro:page-load", arrancar);
if (document.readyState !== "loading") arrancar();
else document.addEventListener("DOMContentLoaded", arrancar, { once: true });

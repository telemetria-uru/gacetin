// Utilidades comunes de Gacetín (web): llamadas a la API, avisos y cascada.
document.documentElement.classList.add("js");

window.gacetin = {
  async api(method, path, body) {
    const res = await fetch(path, {
      method,
      headers: body ? { "Content-Type": "application/json" } : {},
      body: body ? JSON.stringify(body) : undefined,
    });
    let data = {};
    try { data = await res.json(); } catch {}
    if (!res.ok) throw new Error(data.detail || `Error ${res.status}`);
    return data;
  },
  aviso(texto) {
    const p = document.createElement("p");
    p.className = "aviso-flotante";
    p.setAttribute("role", "status");
    p.textContent = texto;
    document.body.append(p);
    setTimeout(() => p.remove(), 2600);
  },
};

// Cascada: alternativa para navegadores sin sibling-index()
if (!CSS.supports("animation-delay: calc(sibling-index() * 0.1s)")) {
  addEventListener("DOMContentLoaded", () => {
    for (const lista of document.querySelectorAll(".cascada")) {
      [...lista.children].forEach((el, i) => el.style.setProperty("--sibling-index", Math.min(i + 1, 14)));
    }
  });
}

// Acciones declarativas: <button data-api="POST /api/..." data-body='{"x":1}' data-ok="Hecho" data-recargar>
document.addEventListener("click", async (e) => {
  const b = e.target.closest("[data-api]");
  if (!b) return;
  e.preventDefault();
  if (b.dataset.confirmar && !confirm(b.dataset.confirmar)) return;
  const [method, path] = b.dataset.api.split(" ");
  b.disabled = true;
  try {
    await window.gacetin.api(method, path, b.dataset.body ? JSON.parse(b.dataset.body) : undefined);
    if (b.dataset.ok) window.gacetin.aviso(b.dataset.ok);
    if ("recargar" in b.dataset) location.replace(location.href);
  } catch (err) {
    window.gacetin.aviso(err.message);
  } finally {
    b.disabled = false;
  }
});

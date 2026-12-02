// Direcciones de las páginas según el idioma: español para «es», inglés para los demás.
// Los archivos de src/pages usan el nombre en español; la versión inglesa se reescribe en el middleware.
const PARES: [es: string, en: string][] = [
  ["planes", "plans"],
  ["entrar", "login"],
  ["fuentes", "sources"],
  ["lectores", "readers"],
  ["ajustes", "settings"],
  ["articulo", "article"],
  ["pago", "payment"],
  ["terminos", "terms"],
  ["privacidad", "privacy"],
  ["agradecimientos", "thanks"],
  ["autores", "authors"],
  ["guia-kindle", "kindle-guide"],
];

/** Cambia el primer tramo de una ruta propia («/ajustes?x#y») al idioma pedido; lo demás queda igual. */
export function rutaEn(idioma: string, ruta: string) {
  return ruta.replace(/^\/([a-z-]+)(?=[/?#]|$)/, (todo, tramo) => {
    const par = PARES.find((p) => p.includes(tramo));
    return par ? "/" + par[idioma === "es" ? 0 : 1] : todo;
  });
}

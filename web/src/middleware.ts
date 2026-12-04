import { defineMiddleware } from "astro:middleware";
import { usuario } from "./lib/api";
import { idiomaDeCabecera } from "./lib/i18n";
import { rutaEn } from "./lib/rutas";

/** Rutas en el idioma de quien mira: redirige a la suya, sirve la página y traduce los enlaces internos. */
export const onRequest = defineMiddleware(async (context, next) => {
  const { pathname, search } = context.url;
  // Solo páginas: ni la API ni los archivos estáticos
  if (!["GET", "HEAD"].includes(context.request.method) || pathname.startsWith("/api/") || /\.\w+$/.test(pathname) || pathname.startsWith("/_")) {
    return next();
  }
  // El idioma de la cuenta manda; sin sesión, el del navegador
  const user = context.request.headers.has("cookie") ? await usuario(context as any) : null;
  const idioma = user?.idioma ?? idiomaDeCabecera(context.request.headers.get("accept-language"));
  // La antigua página de registro ahora es parte del acceso
  if (pathname === "/registro" || pathname === "/signup") {
    return new Response(null, { status: 302, headers: { location: rutaEn(idioma, "/entrar?nuevo"), vary: "Accept-Language, Cookie" } });
  }
  const suya = rutaEn(idioma, pathname);
  if (suya !== pathname) {
    return new Response(null, { status: 302, headers: { location: suya + search, vary: "Accept-Language, Cookie" } });
  }
  const archivo = rutaEn("es", pathname);
  const res = await (archivo !== pathname ? next(archivo + search) : next());
  if (idioma === "es" || !res.headers.get("content-type")?.includes("text/html")) return res;
  const html = (await res.text()).replace(/(\s(?:href|action)=")(\/[^"]*)/g, (_, attr, ruta) => attr + rutaEn(idioma, ruta));
  const headers = new Headers(res.headers);
  headers.delete("content-length");
  return new Response(html, { status: res.status, headers });
});

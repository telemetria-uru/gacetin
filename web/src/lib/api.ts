// Llamadas a la API en Rust desde el servidor de Astro, reenviando la cookie de sesión del visitante.
import type { AstroGlobal } from "astro";
import { TEMAS } from "./temas";
import { LOCALES, idiomaDeCabecera, textos, type Idioma, type Textos } from "./i18n";

const API = process.env.API_URL ?? "http://127.0.0.1:8090";

export class SinSesion extends Error {}

/** Datos de la API. Devuelve null si no existe (404): la página debe responder con su 404. */
export async function api<T = any>(Astro: AstroGlobal, path: string): Promise<T> {
  const res = await fetch(API + path, {
    headers: { cookie: Astro.request.headers.get("cookie") ?? "" },
  });
  if (res.status === 401) throw new SinSesion();
  if (res.status === 404) return null as T;
  if (!res.ok) throw new Error(`API ${path}: ${res.status}`);
  return res.json();
}

export type Usuario = { username: string; display_name: string; tema: string; idioma: Idioma };

/** Usuario de la sesión, o null si no hay. */
export async function usuario(Astro: AstroGlobal): Promise<Usuario | null> {
  try {
    return await api(Astro, "/api/yo");
  } catch (e) {
    if (e instanceof SinSesion) return null;
    throw e;
  }
}

export type Contexto = { user: Usuario | null; idioma: Idioma; tema: string; t: Textos; locale: string };

/** Usuario, idioma (el suyo o el del navegador), tema y textos de la página. */
export async function contexto(Astro: AstroGlobal): Promise<Contexto> {
  const user = await usuario(Astro);
  const idioma = (user?.idioma ?? idiomaDeCabecera(Astro.request.headers.get("accept-language"))) as Idioma;
  let tema = (TEMAS as readonly string[]).includes(user?.tema ?? "") ? user!.tema : "clasico";
  // Solo en desarrollo: ?tema=x para ver cualquier tema sin cambiar el guardado
  const probar = import.meta.env.DEV ? Astro.url.searchParams.get("tema") : null;
  if (probar && (TEMAS as readonly string[]).includes(probar)) tema = probar;
  return { user, idioma, tema, t: textos(idioma), locale: LOCALES[idioma] ?? "es-ES" };
}

/** «lunes, 23 de noviembre de 2026» en el idioma de la página. */
export const fechaLarga = (locale: string, d = new Date()) =>
  new Intl.DateTimeFormat(locale, { weekday: "long", day: "numeric", month: "long", year: "numeric" }).format(d);

/** «23 nov 2026» en el idioma de la página. */
export function fechaCorta(iso: string | null | undefined, locale: string) {
  if (!iso) return "";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso.slice(0, 10);
  return new Intl.DateTimeFormat(locale, { day: "numeric", month: "short", year: "numeric" }).format(d);
}

export const dominio = (u?: string | null) => (u ?? "").replace(/^https?:\/\//, "").replace(/^www\./, "").split("/")[0];

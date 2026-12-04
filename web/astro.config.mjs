// @ts-check
import { defineConfig } from "astro/config";
import node from "@astrojs/node";

// Las páginas se renderizan en el servidor (Node). /api/* lo sirve la API en Rust:
// en producción lo enruta Caddy; en desarrollo, el proxy de Vite.
const API = process.env.API_URL ?? "http://127.0.0.1:8090";

export default defineConfig({
  output: "server",
  adapter: node({ mode: "standalone" }),
  // La API ya valida su propio origen; las acciones de la web van a /api con la cookie SameSite=Lax.
  security: { checkOrigin: false },
  vite: {
    server: { proxy: { "/api": { target: API, changeOrigin: false } } },
  },
});

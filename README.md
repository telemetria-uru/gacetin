# Gacetín

> **Esta es la versión distribuida de Gacetín** para el trabajo especial de grado (aplicación observada por el sistema de telemetría). La API en Rust está partida en pasarela + 4 servicios gRPC sobre PostgreSQL: ver [DISTRIBUIDO.md](DISTRIBUIDO.md). Las secciones de despliegue de abajo describen la versión de un solo nodo.


Lector RSS social con aspecto de periódico y edición para Kindle (KOReader).

- **`api/`** — Rust (Axum + SQLite): feeds RSS/Atom con autodescubrimiento, filtros de vídeo/audio,
  recomendaciones, subrayados, lectores y la edición EPUB (día, semana, mes) con imágenes para e-ink.
- **`web/`** — Astro con renderizado en servidor (Node): portada, artículos con subrayado al seleccionar,
  «Cartas al director», fuentes, lectores y perfiles, con transiciones entre páginas y animaciones.
- **`koreader/gacetin.koplugin`** — plugin de KOReader: todo lo de la web desde el Kindle.

En producción, Caddy envía `/api/*` a la API y el resto a la web.

## Desarrollo

```sh
cd api && GACETIN_DB=../data/gacetin.db GACETIN_ADDR=127.0.0.1:8090 cargo run
cd web && npm install && npx astro dev   # el proxy de Vite manda /api a :8090
```

## Despliegue (mpc-server)

La web se compila en el Mac: las herramientas de Astro necesitan AVX y el procesador del servidor no lo tiene.

```sh
(cd web && npm run build)
rsync -a --exclude target --exclude node_modules --exclude .astro --exclude data ./ mpc-server:docker/gacetin/
ssh mpc-server 'cd ~/docker/gacetin && docker compose up -d --build'
```

Puertos: API 8051, web 8052. Variables de la API: `GACETIN_DB`, `GACETIN_SECURE_COOKIES`, `GACETIN_ALLOW_SIGNUP`, `GACETIN_NO_REFRESH`.

## Usuarios de prueba

`lucia_lee`, `tomas_cine`, `vale_tech` y `diego_ink` (bio con «(cuenta de prueba)»). Para borrarlos con todo lo suyo:

```sql
DELETE FROM users WHERE bio LIKE '%(cuenta de prueba)';
```

## API usada por el Kindle (token por `Authorization: Bearer` o `?token=`)

`/api/yo`, `/api/edicion.epub?tipo=dia|semana|mes`, `/api/subrayados`, `/api/recomendar`, `/api/no-recomendar`,
`/api/articulo?titulo=`, `/api/actividad`, `/api/fuentes` (+ `/{id}/seguir|quitar|filtros`), `/api/lectores?q=`,
`/api/seguir/{u}`, `/api/dejar/{u}`, `/api/u/{u}`, `/api/perfil`.

## Plan de pago (Pro)

Lo que se cobra: envío automático de la edición al Kindle. Los temas son gratis.

Hoy el cobro usa una **pasarela simulada propia** (Stripe no está disponible en Colombia). Sirve para probar todo el flujo,
pero **no debe usarse en producción**: cualquiera con la tarjeta de prueba obtiene el plan sin pagar. Para cobrar de verdad
hay que sustituir `checkout` y `confirmar` (en `api/src/plan.rs`) por una pasarela real; la activación del plan es `activar_plan`.

| Variable (API) | Para qué |
| --- | --- |
| `GACETIN_COBRO=1` | Enciende el plan de pago. Sin ella todo queda abierto (desarrollo) |
| `GACETIN_PASARELA_SIMULADA=1` | Habilita la pasarela de pruebas (tarjetas `4242 4242 4242 4242` ok y `4000 0000 0000 0002` rechazada) |
| `PRECIO_MENSUAL_CENTAVOS`, `PRECIO_ANUAL_CENTAVOS` | Precios en centavos de dólar (por defecto 100 y 1000) |
| `SMTP_HOST`, `SMTP_PORT`, `SMTP_USER`, `SMTP_PASS`, `SMTP_FROM` | Correo saliente para el envío al Kindle; `SMTP_FROM` es el remitente que cada usuario aprueba en Amazon |

Variables de la web: `PRECIO_MENSUAL` y `PRECIO_ANUAL` (texto que se muestra en la landing, por defecto `1 USD` y `10 USD`).

## Respeto a los autores

- Los enlaces al original llevan `utm_source=gacetin&utm_medium=lector&utm_campaign=…` (web, EPUB y exportación de subrayados), para que el autor vea esas visitas en sus analíticas.
- El lector se identifica como `Gacetin/0.2 (+<GACETIN_PUBLIC_URL>/autores)`; la página `/autores` explica qué hacemos y cómo pedir la retirada.
- `GACETIN_BLOQUEADOS=ejemplo.com,otro.org` (API): impide añadir esos sitios (y sus subdominios) y borra sus feeds y artículos en cada ronda de actualización.
- `CONTACTO_AUTORES=correo@…` (web): dirección que muestra `/autores` para pedir la retirada. **Hay que configurarla antes de abrir al público.**
- Solo se muestra lo que trae el feed (resumen o contenido); no se raspan las páginas.

## Beneficios del plan Pro

Envío automático al Kindle, edición ampliada (hasta el doble de artículos), palabras silenciadas,
exportación de subrayados en Markdown e insignia Pro en el perfil.

## Migración desde MyBlogs

El producto se llamaba MyBlogs. Todo el código usa ya el nombre Gacetín; estos son los pasos para quien tenga una instalación anterior.

**Servidor** (los datos viven en `./data` dentro de la carpeta de despliegue, así que se mueve la carpeta entera, no se copia vacía):
1. `ssh mpc-server 'cd ~/docker/myblogs && docker compose down'`
2. `ssh mpc-server 'mv ~/docker/myblogs ~/docker/gacetin'`
3. Sincronizar el código nuevo y `docker compose up -d --build` en `~/docker/gacetin`. Al arrancar, la API renombra sola `data/myblogs.db` a `data/gacetin.db` (junto con `-wal` y `-shm`).
4. Las variables de entorno cambiaron de prefijo: `MYBLOGS_*` es ahora `GACETIN_*` (el `docker-compose.yml` ya lo trae). Si se arranca a mano, hay que renombrarlas.
5. Los contenedores pasan a llamarse `gacetin-api` y `gacetin-web`: actualizar Caddy y cualquier panel que los nombre.

**Kindle:** borrar `koreader/plugins/myblogs.koplugin` y `koreader/patches/2-myblogs-primero.lua`, copiar `koreader/gacetin.koplugin` y `koreader/patches/2-gacetin-primero.lua` y reiniciar KOReader. El plugin nuevo hereda el servidor y el token que ya estaban guardados; no hace falta configurarlo otra vez.

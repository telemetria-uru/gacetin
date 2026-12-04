# Gacetín distribuido

Versión de Gacetín partida en servicios para usarla como **aplicación observada** en el trabajo especial de grado
*Sistema distribuido para el monitoreo y análisis de métricas de rendimiento*. Es una copia aparte: la
producción (gacetin.marcelopcx.me) sigue con el servidor de un solo nodo.

La web (Astro) y el plugin de KOReader **no cambian**: la pasarela conserva exactamente las rutas `/api/*`,
sus respuestas JSON y la cookie de sesión.

## Arquitectura

```
navegador / Kindle ──HTTP/1.1──▶ pasarela :8080 ──gRPC (h2c)──▶ lectores  :50051 ─┐
                                                   ├─────────▶ fuentes   :50052 ─┤
                                                   ├─────────▶ ediciones :50053 ─┼─▶ PostgreSQL
                                                   └─────────▶ imágenes  :50054 ─┘
                                               ediciones ──gRPC──▶ imágenes
generador de carga ──HTTP/1.1──▶ pasarela   y   ──gRPC directo──▶ lectores
```

| Servicio | Responsabilidad | gRPC | HTTP auxiliar |
|---|---|---|---|
| `pasarela` | Única entrada HTTP/1.1. Autentica con `Lectores.Autenticar` y traduce cada ruta a una llamada gRPC | — | 8080 |
| `lectores` | Cuentas y sesiones, portada, artículos, recomendaciones, subrayados, lectores, plan | 50051 | 9051 |
| `fuentes` | Alta, importación y filtros de feeds; refresco periódico repartido entre réplicas | 50052 | 9052 |
| `ediciones` | EPUB y PDF; envíos programados por correo (una réplica líder) | 50053 | 9053 |
| `imagenes` | Imágenes de los artículos para las ediciones (caché por nodo) y fotos de perfil | 50054 | 9054 |

El contrato está en [`proto/gacetin.proto`](proto/gacetin.proto). Cada operación es un RPC propio
(`/gacetin.Lectores/Portada`, `/gacetin.Fuentes/Anadir`…), así que el agente ve rutas gRPC distintas. Las
peticiones comparten el mensaje `Peticion` (usuario, parámetros, cuerpo JSON, binario) y las respuestas son
`Vista` (JSON con el mismo formato que la API HTTP) o `Archivo` (EPUB, PDF, Markdown, imagen).

El gRPC interno viaja **en claro (h2c, sin TLS)** para que el agente pueda decodificar las tramas HTTP/2, HPACK
y `grpc-status`.

## Qué resuelve como sistema distribuido

| Problema | Solución |
|---|---|
| Estado compartido entre nodos | PostgreSQL único; los servicios no guardan estado (sesiones, límites y fotos en la base) |
| Varias réplicas refrescando feeds | Cada réplica reserva lotes con `UPDATE … WHERE id IN (SELECT … FOR UPDATE SKIP LOCKED)`; la reserva caduca a los 10 min si la réplica cae. `feeds.ultimo_nodo` registra quién lo bajó |
| Envíos programados sin duplicados | Elección de líder con `pg_try_advisory_lock` sobre una conexión propia; si la líder cae, Postgres libera el candado y otra réplica lo toma (≤ 15 s) |
| Esquema aplicado por varias réplicas a la vez | `pg_advisory_xact_lock` alrededor del esquema al arrancar |
| Límites de intentos (login, registro, PDF) | Tabla `limites` en Postgres: valen para todas las réplicas |
| Balanceo | `*_URLS` admite varias direcciones (`http://n2:50051,http://n3:50051`): el canal tonic reparte las llamadas |
| Fallos transitorios | Plazo (deadline) por llamada y reintentos con espera exponencial ante `UNAVAILABLE`, solo en llamadas idempotentes (`GRPC_REINTENTOS`, 2 por defecto) |
| Errores entre servicios | El código HTTP original viaja en los metadatos `x-http-status`; la pasarela lo restaura. Sin él, se traduce el estado gRPC (`UNAVAILABLE`→503, `DEADLINE_EXCEEDED`→504…) |
| Salud | `grpc.health.v1` en cada servicio (pasa a `NOT_SERVING` si pierde la base) y `/salud` HTTP; `GET /salud` en la pasarela resume los cuatro |
| Trazabilidad | `x-request-id` generado en la pasarela, propagado en los metadatos gRPC y devuelto al cliente; logs JSON con servicio y nodo (`LOG_JSON=1`) |
| Apagado | SIGTERM: se dejan de aceptar conexiones y se terminan las peticiones en curso |

## Inyección de fallos (PF-03 y PF-04)

Variables de entorno o en caliente, en cualquier servicio:

```sh
# 10 % de respuestas HTTP 500 en la pasarela
curl -X POST http://nodo1:8080/admin/fallos -H "x-admin-token: $ADMIN_TOKEN" \
     -H 'content-type: application/json' -d '{"http_500": 0.10}'
# 5 % de llamadas gRPC con UNAVAILABLE en lectores (puerto auxiliar 9051)
curl -X POST http://nodo2:9051/admin/fallos -H "x-admin-token: $ADMIN_TOKEN" \
     -H 'content-type: application/json' -d '{"grpc": 0.05, "grpc_codigo": "INTERNAL", "latencia_ms": 0}'
# contadores (peticiones vistas y fallos inyectados) y puesta a cero antes de cada prueba
curl http://nodo2:9051/admin/fallos -H "x-admin-token: $ADMIN_TOKEN"
curl -X DELETE http://nodo2:9051/admin/fallos/contadores -H "x-admin-token: $ADMIN_TOKEN"
```

| Campo | Efecto |
|---|---|
| `http_500` | Fracción de peticiones HTTP que responden 500 (solo la pasarela). Cabecera `x-fallo-inyectado: http-500` |
| `grpc`, `grpc_codigo` | Fracción de llamadas gRPC que terminan con ese estado (`UNAVAILABLE`, `INTERNAL`, `DEADLINE_EXCEEDED`, `RESOURCE_EXHAUSTED`…). Metadato `x-fallo-inyectado: grpc` |
| `latencia_ms` | Latencia añadida a cada petición |

Las sondas de salud nunca fallan a propósito. Con `GRPC_REINTENTOS=2` los `UNAVAILABLE` inyectados en lecturas
se reintentan (el agente ve los intentos; el cliente, casi siempre un 200). Para que cada fallo llegue tal cual al
cliente, usa `GRPC_REINTENTOS=0`.

## Generador de carga

```sh
carga feeds   --escuchar 0.0.0.0:8099 --feeds 40          # feeds RSS sintéticos con imágenes (sin internet)
carga sembrar --base http://nodo1:8080 --feeds-url http://nodo1:8099 --usuarios 50 --feeds 40
carga correr  --base http://nodo1:8080 --usuarios 50 --duracion 600 --pausa-ms 1000 \
              --grpc-directo http://nodo2:50051 --salida /informes/prueba.json
```

`correr` mantiene **el mismo número de usuarios** durante toda la ventana, cada uno con una pausa constante entre
operaciones. La mezcla por defecto es
`portada:35,articulo:25,recomendar:6,subrayar:6,fuentes:6,lectores:5,perfil:5,actividad:5,seguir:2,epub:3,grpc_portada:1,grpc_perfil:1`
(se cambia con `--mezcla`). Al terminar imprime, y guarda en JSON, el total por operación, los códigos HTTP y gRPC
y las latencias p50/p95/p99: es la referencia con la que se comparan los contadores del interceptor.

## Desplegar

**Una máquina** (integración): `docker compose up -d --build` (antes, `cd web && npm ci && npm run build`).
Pasarela en `:8060`, web en `:8061`.

**Laboratorio de cinco nodos**: [`despliegue/laboratorio/`](despliegue/laboratorio/docker-compose.yml). Copia el
repositorio y `.env.ejemplo` como `.env` (mismo contenido) en cada nodo, construye la imagen
(`docker build -t gacetin-distribuido:latest .`) y en el nodo N ejecuta `docker compose --profile nodoN up -d`.
Arranca primero el nodo 1 (base de datos).

## Direcciones internas

Gacetín descarga las direcciones que escriben los usuarios, así que solo acepta IP públicas: también lo comprueba al
resolver el nombre y en cada redirección. La excepción son los feeds sintéticos, que se indican como `host:puerto` en
`GACETIN_HOSTS_INTERNOS` (los dos `docker-compose.yml` ya lo traen). En el laboratorio, `--feeds-url` debe llevar la
misma IP: `http://<NODO1_IP>:8099`.

## Datos

La base arranca vacía. Para partir de una copia de la versión de un solo nodo:

```sh
DATABASE_URL=postgres://gacetin:…@nodo1:5432/gacetin migrar-sqlite gacetin.db data/avatares
```

## Mediciones de referencia (Mac, compilación release, 20 usuarios, pausa 500 ms, 60 s)

2309 peticiones (38,5/s), todas correctas. Portada p50 10,7 ms / p95 21,3 ms; artículo p50 8,8 ms; EPUB p50 256 ms.
Con 10 % de HTTP 500 y 5 % de `UNAVAILABLE` en lectores, el generador contó ≈ 9,3 % de 500 y 4 respuestas 503 en
escrituras (no se reintentan); los fallos en lecturas se absorbieron con reintentos.

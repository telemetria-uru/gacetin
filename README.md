<p align="center">
  <img src="docs/identidad/logo.svg" alt="Gacetín" width="120">
</p>

<h1 align="center">Gacetín</h1>

<p align="center">
  Las noticias de la gente que lees
  <br>
  Un periódico diario hecho con los blogs que sigues
</p>

Gacetín reúne feeds RSS y Atom en una portada con cara de periódico. Se lee en el navegador, se subraya, se
recomienda a otros lectores y se lleva al Kindle como EPUB. Sin anuncios y sin un algoritmo que decida el orden:
entra lo que escriben las fuentes que cada persona elige.

> **Trabajo Especial de Grado**, Universidad Rafael Urdaneta. Esta es la aplicación que observa el sistema de
> telemetría. Las figuras de abajo son la interfaz del producto, con una edición de muestra. No es el Gacetín de
> producción.

El mismo día, cuatro temas.

<table>
<tr>
<td width="50%" valign="top">
<strong>Clásico</strong><br>
<img src="web/public/landing/web-clasico.webp" alt="Portada clásica: titular en negro sobre papel y la columna de recomendaciones">
</td>
<td width="50%" valign="top">
<strong>Noir</strong><br>
<img src="web/public/landing/web-noir.webp" alt="Portada noir: cabecera en rojo y titular en mayúsculas">
</td>
</tr>
<tr>
<td width="50%" valign="top">
<strong>Punk</strong><br>
<img src="web/public/landing/web-punk.webp" alt="Portada punk: el nombre recortado en papeles de colores y las recomendaciones como notas pegadas">
</td>
<td width="50%" valign="top">
<strong>Contemporáneo</strong><br>
<img src="web/public/landing/web-contemporaneo.webp" alt="Portada contemporánea: la noticia destacada sobre azul y la lista de lo último">
</td>
</tr>
</table>

## Características

<table width="100%">
<tr>
<td valign="top" width="65%">

- **Cuatro temas de portada**: clásico, noir, punk y contemporáneo. El mismo día, cuatro maneras de leerlo.
- **Feeds RSS y Atom**: alta, importación y filtros. Lo que no trae el feed no se busca en la página del autor.
- **Lectura social**: subrayados, recomendaciones y lectores a los que se sigue.
- **Edición para Kindle**: EPUB del día, de la semana o del mes, con imágenes pensadas para tinta electrónica.
- **Plugin de KOReader**: lo mismo que la web, desde el lector.
- La entrada HTTP es una sola. Detrás, cuatro servicios en Rust hablan por gRPC y comparten PostgreSQL.

</td>
<td valign="top" align="center" width="35%">
<img src="web/public/landing/foto-movil-noir.webp" alt="La portada en un teléfono, con el tema noir" width="240">
</td>
</tr>
</table>

## Cómo funciona

![El navegador y el Kindle llegan a la pasarela. Ella reparte cada petición entre lectores, fuentes, ediciones e imágenes, y todos guardan el estado en PostgreSQL](docs/diagramas/arquitectura.svg)

1. La **pasarela** es la única puerta HTTP/1.1. Conserva las rutas `/api/*` que ya usaban la web y el Kindle.
2. **Lectores** guarda cuentas, sesiones, la portada, los artículos y los subrayados.
3. **Fuentes** da de alta los feeds y los refresca. Si hay varias réplicas, se reparten los lotes sin pisarse.
4. **Ediciones** arma el EPUB y el PDF. **Imágenes** guarda las fotos de los artículos y los retratos.

El contrato está en [`proto/gacetin.proto`](proto/gacetin.proto). El gRPC interno viaja en claro para que el agente
de telemetría pueda leer las peticiones. El detalle de fallos, réplicas y del generador de carga está en
[DISTRIBUIDO.md](DISTRIBUIDO.md).

## Inicio rápido

Con Docker, en una sola máquina. La web se compila en local porque su imagen solo copia `dist/`:

```bash
git clone https://github.com/telemetria-uru/gacetin.git
cd gacetin
cd web && npm ci && npm run build && cd ..
docker compose up -d --build
```

El periódico queda en **http://localhost:8061** y la pasarela en el puerto **8060** (la primera vez tarda mientras compila los servicios en Rust).

Para detenerlo:

```bash
docker compose down      # añade -v para borrar también los datos
```

## Laboratorio

Cinco nodos con reparto desigual de servicios (no son réplicas idénticas):

| Nodo | Qué ejecuta |
|---|---|
| `nodo-1` | Web, pasarela, PostgreSQL y feeds de prueba |
| `nodo-2` | `lectores` y réplica de `fuentes` |
| `nodo-3` | `fuentes` y réplica de `lectores` |
| `nodo-4` | `ediciones` |
| `nodo-5` | `imagenes` y réplica de `ediciones` |

El despliegue está en [`despliegue/laboratorio/`](despliegue/laboratorio/docker-compose.yml). Arranca siempre primero el `nodo-1`, que aloja PostgreSQL.

| Puerto | Servicio | Quién lo necesita |
|---|---|---|
| 8061 | Web | Quien lee el periódico |
| 8060 | Pasarela HTTP | La web, el Kindle y el generador de carga |
| 50051 | `lectores` | La pasarela y el generador de carga |
| 50052 | `fuentes` | La pasarela |
| 50053 | `ediciones` | La pasarela |
| 50054 | `imagenes` | La pasarela y `ediciones` |

## Documentación

| Documento | Contenido |
|---|---|
| [Edición distribuida](DISTRIBUIDO.md) | Réplicas, inyección de fallos, generador de carga y despliegue |
| [Contrato gRPC](proto/gacetin.proto) | Definición de mensajes y RPC por operación |
| [Laboratorio](despliegue/laboratorio/docker-compose.yml) | Servicios y perfiles por nodo |

## Estructura del proyecto

```
proto/        contrato gRPC entre la pasarela y los cuatro servicios
crates/       núcleo compartido y acceso a PostgreSQL
servicios/    pasarela, lectores, fuentes, ediciones e imágenes
herramientas/ generador de carga y migración desde SQLite
web/          el periódico en Astro
koreader/     plugin de KOReader
despliegue/   Docker Compose del laboratorio de cinco nodos
docs/         identidad visual y diagrama de arquitectura
```

## Licencia

El código se publica bajo la [PolyForm Noncommercial License 1.0.0](LICENSE): se puede leer, estudiar, modificar y
usar para fines personales, académicos o de investigación, pero **no con fines comerciales**. Para un uso comercial
hace falta un permiso por escrito de los autores.

El nombre, el logo y la identidad visual de Gacetín no están incluidos en la licencia: ver [MARCA.md](MARCA.md).

## Autores

[Marcelo Perozo](https://marcelopcx.me) y [Andrés Arrias](https://andresarrias.me). Tutor: Ing. Rafael Andrés Mata Ramos.

---

<p align="center"><em>Dedicated to Javier Pérez (<a href="https://github.com/kaucrow">@kaucrow</a>)</em></p>

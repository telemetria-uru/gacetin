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

La web se compila en la máquina local: su imagen de Docker solo copia `dist/`.

```bash
git clone https://github.com/telemetria-uru/gacetin.git
cd gacetin
cd web && npm ci && npm run build && cd ..
docker compose up -d --build
```

El periódico queda en **http://localhost:8061**. La pasarela, en el puerto **8060**. La primera vez tarda, porque
compila los servicios en Rust.

Para detenerlo:

```bash
docker compose down      # con -v borra también los datos
```

## Laboratorio

Cinco nodos. No son copias iguales: cada uno ejecuta una parte.

| Nodo | Qué ejecuta |
|---|---|
| 1 | La web, la pasarela y PostgreSQL |
| 2 | Lectores, y una segunda copia de fuentes |
| 3 | Fuentes, y una segunda copia de lectores |
| 4 | Ediciones |
| 5 | Imágenes, y una segunda copia de ediciones |

El reparto está en [`despliegue/laboratorio/`](despliegue/laboratorio/docker-compose.yml). Hay que arrancar primero
el nodo 1, que es quien tiene la base de datos.

| Puerto | Servicio | Quién lo necesita |
|---|---|---|
| 8061 | Web | Quien lee el periódico |
| 8060 | Pasarela HTTP | La web, el Kindle y el generador de carga |
| 50051 | Lectores | La pasarela |
| 50052 | Fuentes | La pasarela |
| 50053 | Ediciones | La pasarela |
| 50054 | Imágenes | La pasarela y ediciones |

## Documentación

| Documento | Contenido |
|---|---|
| [Edición distribuida](DISTRIBUIDO.md) | Réplicas, fallos, generador de carga y despliegue |
| [Contrato gRPC](proto/gacetin.proto) | Cada operación es una llamada distinta |
| [Laboratorio](despliegue/laboratorio/docker-compose.yml) | Qué contenedor corre en cada nodo |

## Estructura del proyecto

```
proto/        contrato gRPC entre la pasarela y los cuatro servicios
src/          pasarela, lectores, fuentes, ediciones, imágenes y el generador de carga
web/          el periódico en Astro
koreader/     plugin de KOReader
despliegue/   laboratorio de cinco nodos
docs/         logo y diagrama de esta página
```

## Autores

[Marcelo Perozo](https://marcelopcx.me) y [Andrés Arrias](https://andresarrias.me). Tutor: Ing. Rafael Andrés Mata Ramos.

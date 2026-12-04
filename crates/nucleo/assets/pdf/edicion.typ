// Gacetín en PDF: un periódico por tema. Todo el contenido llega en datos.json y se pinta como texto.
#let d = json("datos.json")
#let tema = d.tema

// ---- Estilo de cada medio ----
#let estilos = (
  clasico: (
    papel: rgb("#f7f2e7"), tinta: rgb("#1b1a17"), acento: rgb("#8c1c13"),
    texto: ("Libertinus Serif", "Noto Serif CJK SC"),
    titular: ("Libertinus Serif", "Noto Serif CJK SC"),
    peso: "bold", columnas: 3, mayusculas: false,
  ),
  noir: (
    papel: rgb("#fbf9f5"), tinta: rgb("#101010"), acento: rgb("#c41e2a"),
    texto: ("Libertinus Serif", "Noto Serif CJK SC"),
    titular: ("Anton", "Noto Sans CJK SC"),
    peso: "regular", columnas: 3, mayusculas: true,
  ),
  punk: (
    papel: rgb("#efefea"), tinta: rgb("#161616"), acento: rgb("#ff4f9a"),
    texto: ("Special Elite", "Libertinus Serif", "Noto Serif CJK SC"),
    titular: ("Rubik Mono One", "Anton", "Noto Sans CJK SC"),
    peso: "regular", columnas: 2, mayusculas: true,
  ),
  contemporaneo: (
    papel: rgb("#ffffff"), tinta: rgb("#17191a"), acento: rgb("#1d4ed8"),
    texto: ("Inter", "Helvetica Neue", "Liberation Sans", "Noto Sans CJK SC"),
    titular: ("Inter", "Helvetica Neue", "Liberation Sans", "Noto Sans CJK SC"),
    peso: "bold", columnas: 2, mayusculas: false,
  ),
)
#let e = estilos.at(tema)
#let amarillo = rgb("#ffe94d")

#set document(title: "Gacetín · " + d.fecha, author: "Gacetín")
#set page(
  paper: "a4",
  margin: (x: 13mm, top: 13mm, bottom: 16mm),
  fill: e.papel,
  footer: context {
    set text(size: 7.5pt, fill: e.tinta)
    stack(
      spacing: 7pt,
      line(length: 100%, stroke: 0.5pt + e.tinta),
      grid(columns: (1fr, auto), [Gacetín · #d.fecha], counter(page).display()),
    )
  },
)
#set text(font: e.texto, size: if tema == "contemporaneo" { 9pt } else { 9.5pt }, fill: e.tinta, lang: d.idioma, hyphenate: true)
#set par(
  justify: tema == "clasico" or tema == "noir",
  leading: if tema == "punk" { 0.75em } else { 0.55em },
  spacing: if tema == "punk" { 1.1em } else { 0.75em },
)

#let titular(contenido, tam) = {
  set par(justify: false, leading: if tema == "punk" { 0.4em } else { 0.3em })
  set text(font: e.titular, weight: e.peso, size: if tema == "punk" { tam * 0.72 } else { tam }, hyphenate: false)
  block(below: 0.55em, above: 0.4em, if e.mayusculas { upper(contenido) } else { contenido })
}

// Etiqueta de sección o de fuente
#let etiqueta(contenido) = {
  set text(size: 7.5pt, weight: "bold")
  if tema == "noir" {
    box(fill: e.acento, inset: (x: 4pt, y: 2.5pt), text(fill: white, upper(contenido)))
  } else if tema == "punk" {
    rotate(-1.5deg, box(fill: amarillo, inset: (x: 4pt, y: 2.5pt), upper(contenido)))
  } else if tema == "contemporaneo" {
    box(fill: e.acento.lighten(88%), radius: 8pt, inset: (x: 6pt, y: 3pt), text(fill: e.acento, contenido))
  } else {
    text(fill: e.acento, tracking: 0.8pt, upper(contenido))
  }
}

#let firma(a) = {
  set text(size: 7.5pt, fill: e.tinta.lighten(25%))
  set par(justify: false)
  block(below: 0.6em, (a.autor, a.fecha).filter(x => x != "").join(" · "))
}

#let foto(ruta, alto) = {
  let img = block(width: 100%, height: alto, clip: true, image(ruta, width: 100%, height: alto, fit: "cover"))
  if tema == "noir" { block(stroke: 2pt + e.tinta, img) }
  else if tema == "punk" { rotate(-0.8deg, block(fill: white, inset: 4pt, stroke: 0.5pt + e.tinta, img)) }
  else if tema == "contemporaneo" { block(radius: 6pt, clip: true, img) }
  else { block(stroke: 0.5pt + e.tinta, inset: 2pt, img) }
}

// ---- Cabeceras ----
#let regla(grosor) = line(length: 100%, stroke: grosor + e.tinta)
#let guiones = line(length: 100%, stroke: (paint: e.tinta, thickness: 1pt, dash: "dashed"))

#let cabecera = {
  set par(justify: false, spacing: 0pt)
  set block(spacing: 0pt)
  if tema == "clasico" {
    stack(
      spacing: 0pt,
      align(center, text(font: "UnifrakturMaguntia", size: 52pt)[Gacetín]),
      v(9pt),
      align(center, text(style: "italic", size: 10pt, d.lema)),
      v(9pt),
      regla(1.6pt),
      v(2.5pt),
      regla(0.5pt),
      v(5pt),
      text(size: 8pt, grid(columns: (1fr, 1.3fr, 1fr), upper(d.fecha), align(center, d.edicion), align(right, d.total))),
      v(5pt),
      regla(0.5pt),
      v(2.5pt),
      regla(1.6pt),
    )
  } else if tema == "noir" {
    stack(
      spacing: 6pt,
      grid(
        columns: (auto, 1fr), column-gutter: 8pt, align: horizon,
        box(fill: e.acento, inset: (x: 8pt, y: 6pt), text(font: e.titular, size: 44pt, fill: white)[GACETÍN]),
        stack(spacing: 6pt, text(font: e.titular, size: 13pt, upper(d.lema)), text(size: 8pt, d.edicion + " · " + d.total)),
      ),
      block(fill: e.tinta, width: 100%, inset: (x: 6pt, y: 5pt), text(size: 8.5pt, weight: "bold", fill: amarillo, upper(d.fecha))),
    )
  } else if tema == "punk" {
    let colores = ((e.tinta, white), (amarillo, e.tinta), (white, e.tinta), (e.acento, e.tinta))
    stack(
      spacing: 8pt,
      v(3pt),
      align(center, stack(
        dir: ltr, spacing: 2pt,
        ..("G", "a", "c", "e", "t", "í", "n").enumerate().map(((i, l)) => rotate(
          (-6deg, 4deg, -3deg, 5deg, -4deg, 6deg, -5deg).at(i),
          box(fill: colores.at(calc.rem(i, 4)).at(0), inset: (x: 7pt, y: 6pt), text(font: e.titular, size: 30pt, fill: colores.at(calc.rem(i, 4)).at(1), l)),
        )),
      )),
      align(center, rotate(-1deg, box(fill: white, inset: (x: 8pt, y: 3pt), text(size: 9pt, d.lema)))),
      guiones,
      align(center, text(size: 8pt, d.fecha + " · " + d.edicion + " · " + d.total)),
      guiones,
    )
  } else {
    stack(
      spacing: 9pt,
      grid(
        columns: (auto, auto, 1fr), column-gutter: 7pt, align: (horizon, horizon, right + horizon),
        box(fill: e.acento, radius: 5pt, width: 24pt, height: 24pt, align(center + horizon, text(fill: white, weight: "bold", size: 15pt)[G])),
        text(size: 26pt, weight: "bold", tracking: -0.8pt)[Gacetín],
        text(size: 8pt, fill: e.tinta.lighten(30%))[#d.fecha \ #d.edicion · #d.total],
      ),
      line(length: 100%, stroke: 0.6pt + e.tinta.lighten(80%)),
    )
  }
}

// ---- Piezas comunes del cuerpo de un artículo ----
#let parrafos(a) = {
  for b in a.bloques {
    if b.t == "h" {
      block(above: 1em, below: 0.6em, text(weight: "bold", size: 1.1em, b.x))
    } else if b.t == "c" {
      block(inset: (left: 7pt), stroke: (left: 2.5pt + e.acento), text(style: "italic", b.x))
    } else if b.t == "l" {
      block(inset: (left: 6pt))[• #b.x]
    } else {
      par(b.x)
    }
  }
}

#let recomendacion(a) = if a.recomendado != "" {
  block(text(size: 0.9em, fill: e.acento.darken(15%))[#d.recomendado_por #a.recomendado#if a.comentario != "" [: «#a.comentario»]])
}

#let lectores(a, fondo, radio) = if a.recs.len() > 0 or a.subrayados.len() > 0 {
  block(breakable: false, fill: fondo, width: 100%, inset: 8pt, radius: radio)[
    #set text(size: 0.88em, fill: rgb("#161616"))
    #set par(justify: false)
    #text(weight: "bold", d.dicen_otros)
    #for r in a.recs [
      #parbreak() #r.nombre #d.lo_recomienda#if r.texto != "" [: «#r.texto»]
    ]
    #for s in a.subrayados [
      #parbreak() #highlight(fill: amarillo, s.texto) \ #d.subrayado_por #s.nombre
    ]
  ]
}

#let original(a) = if a.enlace != "" {
  block(text(size: 0.85em, fill: e.acento.darken(15%))[#d.original #link(a.enlace)[#a.fuente ↗]])
}

#let imagen(ruta, ancho, alto) = block(width: ancho, height: alto, clip: true, image(ruta, width: 100%, height: alto, fit: "cover"))

// =====================================================================================
// EL DIARIO: gran formato en columnas
// =====================================================================================
#let diario() = {
  cabecera
  v(10pt)

  if d.articulos.len() == 0 {
    align(center, block(above: 4em, d.vacio))
  } else {
    let principal = d.articulos.first()
    let resto = d.articulos.slice(1, calc.min(d.articulos.len(), 1 + e.columnas * 3))
    etiqueta(principal.fuente)
    titular(principal.titulo, if tema == "noir" { 40pt } else { 29pt })
    if principal.foto != none { foto(principal.foto, 78mm) }
    text(size: 10.5pt, principal.entradilla)
    firma(principal)
    v(2pt)
    line(length: 100%, stroke: 1pt + e.tinta)
    grid(
      columns: (1fr,) * e.columnas,
      column-gutter: 5mm,
      row-gutter: 5mm,
      // Dos filas de avances, para llenar la primera plana
      ..resto.slice(0, calc.min(resto.len(), e.columnas * 2)).map(a => {
        etiqueta(a.fuente)
        titular(a.titulo, 13pt)
        text(size: 8.5pt, a.entradilla)
      }),
    )
  }

  // ---- Páginas interiores: los artículos completos, en columnas ----
  if d.articulos.len() > 0 {
    set page(columns: e.columnas)
    set columns(gutter: 5mm)
    for a in d.articulos {
      block(breakable: false, above: 1.4em, width: 100%)[
        #line(length: 100%, stroke: if tema == "punk" { (paint: e.tinta, thickness: 1pt, dash: "dashed") } else { 1.2pt + e.tinta })
        #v(if tema == "punk" { 1pt } else { -4pt })
        #etiqueta(a.fuente)
        #titular(a.titulo, 15pt)
        #firma(a)
        #if a.foto != none { foto(a.foto, 38mm) }
      ]
      if a.recomendado != "" {
        block(text(size: 8pt, fill: e.acento.darken(15%))[#d.recomendado_por #a.recomendado#if a.comentario != "" [: «#a.comentario»]])
      }
      for b in a.bloques {
        if b.t == "h" {
          block(above: 0.9em, below: 0.5em, text(weight: "bold", size: 10pt, b.x))
        } else if b.t == "c" {
          block(inset: (left: 6pt), stroke: (left: 2pt + e.acento), text(style: "italic", b.x))
        } else if b.t == "l" {
          block(inset: (left: 6pt))[• #b.x]
        } else {
          par(b.x)
        }
      }
      if a.recs.len() > 0 or a.subrayados.len() > 0 {
        block(breakable: false, fill: e.acento.lighten(90%), width: 100%, inset: 6pt, radius: if tema == "contemporaneo" { 5pt } else { 0pt })[
          #set text(size: 8pt)
          #set par(justify: false)
          #text(weight: "bold", d.dicen_otros)
          #for r in a.recs [
            #parbreak() #r.nombre #d.lo_recomienda#if r.texto != "" [: «#r.texto»]
          ]
          #for s in a.subrayados [
            #parbreak() #highlight(fill: amarillo, s.texto) \ #d.subrayado_por #s.nombre
          ]
        ]
      }
      if a.enlace != "" {
        block(text(size: 7.5pt, fill: e.acento.darken(15%))[#d.original #link(a.enlace)[#a.fuente ↗]])
      }
    }
  }
}

// =====================================================================================
// EL TABLOIDE: portada a toda plana, titulares enormes y bloques de color
// =====================================================================================
#let estrella(radio, contenido) = {
  let puntas = 18
  let vertices = range(puntas * 2).map(i => {
    let r = if calc.even(i) { radio } else { radio * 0.8 }
    let ang = i * 180deg / puntas
    (radio + r * calc.cos(ang), radio + r * calc.sin(ang))
  })
  box(width: radio * 2, height: radio * 2)[
    #place(top + left, polygon(fill: amarillo, ..vertices))
    #place(center + horizon, rotate(-12deg, contenido))
  ]
}

#let tabloide() = {
  set page(margin: (x: 10mm, top: 10mm, bottom: 14mm))
  let principal = d.articulos.first()
  let grito(contenido, tam, color) = {
    set par(justify: false, leading: 0.28em)
    set text(font: e.titular, size: tam, fill: color, hyphenate: false)
    upper(contenido)
  }
  // Portada
  block(fill: e.acento, width: 100%, inset: (x: 10pt, top: 10pt, bottom: 12pt))[
    #align(center, text(font: e.titular, size: 78pt, fill: white, tracking: 2pt)[GACETÍN])
  ]
  v(-8pt)
  block(fill: e.tinta, width: 100%, inset: (x: 8pt, y: 6pt))[
    #set text(size: 9pt, weight: "bold", fill: amarillo)
    #grid(columns: (1fr, auto), upper(d.fecha), upper(d.lema))
  ]
  v(2pt)
  grito(principal.titulo, if principal.titulo.len() > 70 { 38pt } else { 48pt }, e.tinta)
  v(4pt)
  block(width: 100%, height: 98mm)[
    #if principal.foto != none {
      imagen(principal.foto, 100%, 98mm)
    } else {
      block(fill: e.tinta, width: 100%, height: 98mm, inset: 14pt, align(horizon, grito(principal.entradilla, 30pt, white)))
    }
    #place(top + right, dx: -6pt, dy: -14pt, estrella(19mm, stack(
      spacing: 5pt,
      align(center, text(font: e.titular, size: 28pt, fill: e.acento)[¡#d.articulos.len()!]),
      align(center, text(size: 7.5pt, weight: "bold", upper(d.total.split(" ").slice(1).join(" ")))),
    )))
    #place(bottom + left, block(fill: e.acento, inset: (x: 9pt, y: 6pt), text(font: e.titular, size: 15pt, fill: white, upper(principal.fuente))))
  ]
  text(size: 11pt, weight: "bold", principal.entradilla)
  v(1fr)
  grid(
    columns: (1fr,) * 3, column-gutter: 3pt,
    ..d.articulos.slice(1, calc.min(d.articulos.len(), 4)).enumerate().map(((i, a)) => {
      let fondo = (e.tinta, e.acento, amarillo).at(i)
      block(fill: fondo, width: 100%, height: 28mm, inset: 7pt, clip: true, grito(a.titulo, 15pt, if i == 2 { e.tinta } else { white }))
    }),
  )
  // Interiores: cada noticia abre a todo lo ancho y sigue en dos columnas
  pagebreak()
  for (i, a) in d.articulos.enumerate() {
    block(breakable: false, width: 100%, above: 1.8em)[
      #block(width: 100%, fill: if calc.even(i) { e.acento } else { e.tinta }, inset: (x: 8pt, y: 4pt), text(font: e.titular, size: 12pt, fill: white, upper(a.fuente)))
      #v(-4pt)
      #grito(a.titulo, if calc.rem(i, 3) == 0 { 34pt } else { 26pt }, e.tinta)
      #firma(a)
      #if a.foto != none { block(stroke: (bottom: 5pt + e.acento), inset: (bottom: 5pt), imagen(a.foto, 100%, if calc.rem(i, 3) == 0 { 80mm } else { 55mm })) }
    ]
    recomendacion(a)
    let total = a.bloques.fold(0, (n, b) => n + b.x.len())
    let corte = 0
    let llevado = 0
    while corte < a.bloques.len() and llevado < total / 2 {
      llevado += a.bloques.at(corte).x.len()
      corte += 1
    }
    grid(
      columns: (1fr, 1fr), column-gutter: 6mm,
      {
        block(text(size: 11pt, weight: "bold", a.entradilla))
        parrafos((bloques: a.bloques.slice(0, corte)))
      },
      {
        parrafos((bloques: a.bloques.slice(corte)))
        lectores(a, amarillo.lighten(55%), 0pt)
        original(a)
      },
    )
  }
}

// =====================================================================================
// EL FANZINE: cuadernillo A5 de recortes, cinta adhesiva y una historia por página
// =====================================================================================
#let cinta(ang) = rotate(ang, box(width: 24mm, height: 6mm, fill: rgb(222, 214, 170, 190)))

#let recortes(titulo, tam) = {
  let estilos-letra = ((e.tinta, white), (white, e.tinta), (amarillo, e.tinta), (e.acento, e.tinta))
  let giros = (-3deg, 2deg, -1deg, 3deg, -2deg, 1deg)
  set par(justify: false, leading: 0.55em)
  for (i, palabra) in titulo.split(" ").filter(p => p != "").enumerate() {
    let (fondo, color) = estilos-letra.at(calc.rem(i, 4))
    let grande = if calc.rem(i, 3) == 1 { tam * 1.18 } else { tam }
    box(rotate(giros.at(calc.rem(i, 6)), reflow: true, box(
      fill: fondo, inset: (x: 5pt, y: 4pt), stroke: if fondo == white { 0.8pt + e.tinta } else { none },
      text(font: if calc.rem(i, 2) == 0 { e.titular } else { e.texto }, size: grande, fill: color, hyphenate: false, upper(palabra)),
    )))
    h(3pt)
  }
}

#let pegada(ruta, alto, ang) = rotate(ang, block(width: 100%)[
  #block(fill: white, inset: 5pt, stroke: 0.6pt + e.tinta, imagen(ruta, 100%, alto))
  #place(top + left, dx: -8mm, dy: -1mm, cinta(-38deg))
  #place(top + right, dx: 8mm, dy: -1mm, cinta(35deg))
])

#let fanzine() = {
  set page(
    paper: "a5", margin: (x: 10mm, top: 10mm, bottom: 13mm),
    footer: context align(if calc.even(counter(page).get().first()) { left } else { right }, rotate(-5deg, box(fill: e.tinta, inset: (x: 6pt, y: 3pt), text(fill: white, size: 8pt, counter(page).display())))),
  )
  set par(justify: false)
  let principal = d.articulos.first()
  // Tapa
  {
    set par(spacing: 0pt)
    let colores = ((e.tinta, white), (amarillo, e.tinta), (white, e.tinta), (e.acento, e.tinta))
    align(center, ("G", "a", "c", "e", "t", "í", "n").enumerate().map(((i, l)) => box(rotate(
      (-9deg, 6deg, -4deg, 8deg, -7deg, 9deg, -6deg).at(i), reflow: true,
      box(fill: colores.at(calc.rem(i, 4)).at(0), inset: (x: 4pt, y: 7pt), text(font: if calc.even(i) { e.titular } else { e.texto }, size: 31pt, fill: colores.at(calc.rem(i, 4)).at(1), l)),
    ))).join(h(0.5pt)))
  }
  v(6pt)
  align(center, rotate(-2deg, box(fill: white, inset: (x: 8pt, y: 4pt), text(size: 9pt, d.lema))))
  v(8pt)
  block(width: 100%)[
    #if principal.foto != none { pegada(principal.foto, 78mm, -2.5deg) }
    #place(bottom + right, dx: 3mm, dy: 7mm, rotate(7deg, box(fill: amarillo, inset: 8pt, stroke: 0.8pt + e.tinta, text(font: e.titular, size: 9pt)[#d.total])))
  ]
  v(16pt)
  recortes(principal.titulo, 17pt)
  v(1fr)
  align(center, text(size: 8pt, d.fecha + " · " + d.edicion))
  // Una historia por página
  for (i, a) in d.articulos.enumerate() {
    pagebreak()
    rotate(if calc.even(i) { -1.5deg } else { 1.5deg }, box(fill: if calc.even(i) { amarillo } else { e.acento }, inset: (x: 7pt, y: 3pt), text(size: 9pt, upper(a.fuente))))
    v(2pt)
    recortes(a.titulo, 15pt)
    firma(a)
    if a.foto != none { v(4pt); pegada(a.foto, 52mm, if calc.even(i) { 2deg } else { -2deg }); v(6pt) }
    if a.recomendado != "" { rotate(-1deg, block(fill: amarillo, width: 100%, inset: 7pt)[#d.recomendado_por #a.recomendado#if a.comentario != "" [: «#a.comentario»]]) }
    parrafos(a)
    lectores(a, rgb("#ffc4dd"), 0pt)
    original(a)
    align(center, text(fill: e.tinta)[✂ - - - - - - - - - - - - - - - - - - -])
  }
}

// =====================================================================================
// EL DIGITAL: revista para pantalla, portada a sangre, tarjetas y lectura a una columna
// =====================================================================================
#let digital() = {
  let ancho = 150mm
  let alto = 210mm
  let suave = rgb("#f1f4f9")
  let gris = rgb("#5b6475")
  set text(size: 10.5pt)
  set par(justify: false, leading: 0.7em, spacing: 1.1em)
  let chip(contenido) = box(fill: amarillo, radius: 3pt, inset: (x: 8pt, y: 4pt), text(size: 8pt, weight: "bold", fill: rgb("#0a1f5c"), contenido))
  let principal = d.articulos.first()
  // Portada a sangre
  page(width: ancho, height: alto, margin: 0pt, fill: rgb("#0b0d12"), footer: none)[
    #if principal.foto != none { place(top + left, imagen(principal.foto, ancho, alto)) }
    #place(top + left, rect(width: ancho, height: alto, stroke: none, fill: gradient.linear(
      (rgb(11, 13, 18, 190), 0%), (rgb(11, 13, 18, 20), 30%), (rgb(11, 13, 18, 150), 60%), (rgb(11, 13, 18, 252), 100%), angle: 90deg,
    )))
    #place(top + left, dx: 11mm, dy: 11mm, block(width: ancho - 22mm)[
      #set text(fill: white)
      #grid(columns: (1fr, auto), align: horizon, text(size: 19pt, weight: "bold", tracking: -0.5pt)[Gacetín], text(size: 8pt, d.fecha))
    ])
    #place(bottom + left, dx: 11mm, dy: -12mm, block(width: ancho - 22mm)[
      #set text(fill: white)
      #chip(principal.fuente)
      #v(2pt)
      #block(par(leading: 0.35em, text(size: 31pt, weight: "bold", tracking: -1pt, hyphenate: false, principal.titulo)))
      #text(size: 11pt, fill: rgb("#c9d1e0"), principal.entradilla)
    ])
  ]
  set page(
    width: ancho, height: alto, margin: (x: 11mm, top: 12mm, bottom: 15mm), fill: white,
    footer: context grid(columns: (1fr, auto), text(size: 8pt, fill: gris)[Gacetín · #d.edicion], box(fill: suave, radius: 20pt, inset: (x: 8pt, y: 3pt), text(size: 8pt, counter(page).display()))),
  )
  // Índice en tarjetas, con enlaces a cada historia
  text(size: 22pt, weight: "bold", tracking: -0.6pt, d.portada)
  v(-4pt)
  text(size: 9pt, fill: gris, d.total)
  v(4pt)
  for (i, a) in d.articulos.enumerate() {
    link(label("a" + str(i)), block(breakable: false, width: 100%, fill: suave, radius: 9pt, inset: 7pt, below: 6pt, grid(
      columns: if a.foto != none { (24mm, 1fr) } else { (1fr,) }, column-gutter: 8pt, align: horizon,
      ..(if a.foto != none { (block(radius: 6pt, clip: true, imagen(a.foto, 24mm, 18mm)),) } else { () }),
      [#text(size: 7.5pt, weight: "bold", fill: e.acento, a.fuente) \ #text(size: 10.5pt, weight: "bold", a.titulo)],
    )))
  }
  for (i, a) in d.articulos.enumerate() {
    pagebreak()
    [#metadata(none) #label("a" + str(i))]
    if a.foto != none { block(radius: 12pt, clip: true, imagen(a.foto, 100%, 68mm)) }
    chip(a.fuente)
    block(above: 0.8em, below: 0.9em, par(leading: 0.35em, text(size: 21pt, weight: "bold", tracking: -0.6pt, hyphenate: false, a.titulo)))
    firma(a)
    v(8pt)
    recomendacion(a)
    parrafos(a)
    v(4pt)
    lectores(a, suave, 9pt)
    if a.enlace != "" { link(a.enlace, box(fill: e.acento, radius: 20pt, inset: (x: 12pt, y: 7pt), text(size: 9pt, weight: "bold", fill: white)[#a.fuente ↗])) }
  }
}

// ---- Cada tema, su formato ----
#if d.articulos.len() == 0 {
  cabecera
  align(center, block(above: 4em, d.vacio))
} else if tema == "noir" {
  tabloide()
} else if tema == "punk" {
  fanzine()
} else if tema == "contemporaneo" {
  digital()
} else {
  diario()
}

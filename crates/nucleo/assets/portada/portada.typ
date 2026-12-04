// Portada de la edición EPUB: una sola página 3:4 (la miniatura que muestran KOReader y el Kindle).
// Todo el contenido llega en datos.json y se pinta como texto. Un diseño por tema.
#let d = json("datos.json")
#let tema = d.tema

#let estilos = (
  clasico: (papel: rgb("#f7f2e7"), tinta: rgb("#1b1a17"), acento: rgb("#8c1c13"),
            texto: ("Libertinus Serif", "Noto Serif CJK SC"), titular: ("Libertinus Serif", "Noto Serif CJK SC")),
  noir: (papel: rgb("#fbf9f5"), tinta: rgb("#101010"), acento: rgb("#c41e2a"),
         texto: ("Libertinus Serif", "Noto Serif CJK SC"), titular: ("Anton", "Noto Sans CJK SC")),
  punk: (papel: rgb("#efefea"), tinta: rgb("#161616"), acento: rgb("#ff4f9a"),
         texto: ("Special Elite", "Libertinus Serif", "Noto Serif CJK SC"), titular: ("Rubik Mono One", "Anton", "Noto Sans CJK SC")),
  contemporaneo: (papel: rgb("#ffffff"), tinta: rgb("#17191a"), acento: rgb("#1d4ed8"),
                  texto: ("Inter", "Liberation Sans", "Noto Sans CJK SC"), titular: ("Inter", "Liberation Sans", "Noto Sans CJK SC")),
)
#let e = estilos.at(tema)
#let amarillo = rgb("#ffe94d")

#set page(width: 120mm, height: 160mm, margin: 7mm, fill: e.papel)
#set text(font: e.texto, size: 9pt, fill: e.tinta, lang: d.idioma, hyphenate: false)
#set par(justify: false, leading: 0.4em, spacing: 0pt)
#set block(spacing: 0pt)

#let principal = if d.titulares.len() > 0 { d.titulares.at(0) } else { none }
#let todos_resto = d.titulares.slice(calc.min(1, d.titulares.len()))
// Con foto caben tres titulares más; sin foto, seis (llenan la página)
#let resto = todos_resto.slice(0, calc.min(if d.foto != none { 3 } else { 6 }, todos_resto.len()))
#let regla(g) = line(length: 100%, stroke: g + e.tinta)
#let foto(alto) = if d.foto != none {
  block(width: 100%, height: alto, clip: true, image(d.foto, width: 100%, height: alto, fit: "cover"))
}

// ---------------- El Diario ----------------
#let diario() = {
  align(center, text(font: "UnifrakturMaguntia", size: 54pt)[Gacetín])
  v(4pt)
  align(center, text(style: "italic", size: 9pt, d.lema))
  v(6pt); regla(1.6pt); v(2pt); regla(0.5pt); v(4pt)
  text(size: 7pt, grid(columns: (1.5fr, 1.5fr, 0.6fr), upper(d.fecha), align(center, upper(d.edicion)), align(right, d.total)))
  v(4pt); regla(0.5pt); v(2pt); regla(1.6pt)
  v(9pt)
  if principal != none {
    text(size: 7.5pt, fill: e.acento, weight: "bold", upper(principal.fuente))
    v(4pt)
    text(font: e.titular, weight: "bold", size: 25pt, principal.titulo)
    v(8pt)
    foto(42mm)
    v(5pt)
    if principal.entradilla != "" { text(size: 9pt, style: "italic", principal.entradilla) }
  } else {
    align(center, text(size: 12pt, style: "italic", d.vacio))
  }
  v(1fr)
  if resto.len() > 0 {
    regla(0.8pt); v(5pt)
    grid(
      columns: (1fr,) * calc.min(3, resto.len()), column-gutter: 8pt, row-gutter: 9pt,
      stroke: (x, y) => if x > 0 { (left: 0.4pt + e.tinta) },
      inset: (x, y) => if x > 0 { (left: 6pt) } else { 0pt },
      ..resto.map(a => [
        #text(size: 6.5pt, weight: "bold", upper(a.fuente)) \
        #v(2pt)
        #text(font: e.titular, weight: "bold", size: 10.5pt, a.titulo)
      ]),
    )
  }
}

// ---------------- El Tabloide ----------------
#let tabloide() = {
  block(fill: e.acento, width: 100%, inset: (x: 8pt, y: 8pt),
    align(center, text(font: e.titular, size: 62pt, fill: white, tracking: 2pt)[GACETÍN]))
  block(fill: e.tinta, width: 100%, inset: (x: 7pt, y: 5pt),
    grid(columns: (1fr, auto), text(size: 8pt, weight: "bold", fill: amarillo, upper(d.fecha)),
         text(size: 8pt, weight: "bold", fill: white, upper(d.total))))
  v(8pt)
  if principal != none {
    text(font: e.titular, size: 40pt, upper(principal.titulo))
    v(8pt)
    if d.foto != none { block(stroke: 2.5pt + e.tinta, foto(44mm)) }
  } else {
    text(font: e.titular, size: 34pt, upper(d.vacio))
  }
  v(1fr)
  for (i, a) in resto.enumerate() {
    block(width: 100%, fill: if calc.even(i) { e.tinta } else { e.acento }, inset: (x: 7pt, y: 5pt),
      text(font: e.titular, size: 12pt, fill: white, upper(a.titulo)))
    v(3pt)
  }
  v(2pt)
  align(right, text(size: 7pt, weight: "bold", upper(d.edicion)))
}

// ---------------- El Fanzine ----------------
#let fanzine() = {
  let colores = ((e.tinta, white), (amarillo, e.tinta), (white, e.tinta), (e.acento, e.tinta))
  v(4pt)
  align(center, stack(dir: ltr, spacing: 2pt,
    ..("G", "a", "c", "e", "t", "í", "n").enumerate().map(((i, l)) => rotate(
      (-6deg, 4deg, -3deg, 5deg, -4deg, 6deg, -5deg).at(i),
      box(fill: colores.at(calc.rem(i, 4)).at(0), stroke: 0.6pt + e.tinta, inset: (x: 6pt, y: 6pt),
        text(font: if calc.even(i) { e.titular } else { e.texto }, size: 30pt, fill: colores.at(calc.rem(i, 4)).at(1), l))))))
  v(8pt)
  align(center, rotate(-1.5deg, box(fill: white, stroke: 0.6pt + e.tinta, inset: (x: 8pt, y: 4pt),
    text(size: 8pt, d.fecha + " · " + d.edicion))))
  v(10pt)
  if d.foto != none {
    align(center, rotate(2deg, block(width: 88%, fill: white, inset: 5pt, stroke: 0.6pt + e.tinta, foto(46mm))))
    place(dx: 6mm, dy: -50mm, rotate(-35deg, box(width: 22mm, height: 6mm, fill: rgb(222, 214, 170, 200))))
    v(10pt)
  }
  if principal != none {
    rotate(-1deg, box(fill: amarillo, inset: 7pt, stroke: 0.8pt + e.tinta,
      text(font: e.titular, size: 17pt, upper(principal.titulo))))
  }
  v(1fr)
  for (i, a) in resto.enumerate() {
    align(if calc.even(i) { left } else { right }, rotate(if calc.even(i) { -1deg } else { 1.2deg },
      box(fill: white, inset: (x: 6pt, y: 4pt), stroke: (paint: e.tinta, thickness: 0.8pt, dash: "dashed"),
        text(size: 9.5pt, "✂ " + a.titulo))))
    v(4pt)
  }
  place(bottom + right, dx: 2mm, dy: 2mm, rotate(8deg, box(fill: e.acento, inset: 7pt, stroke: 0.8pt + e.tinta,
    text(font: e.titular, size: 9pt, d.total))))
}

// ---------------- El Digital ----------------
#let digital() = {
  grid(columns: (auto, auto, 1fr), column-gutter: 7pt, align: (horizon, horizon, right + horizon),
    box(fill: e.acento, radius: 6pt, width: 28pt, height: 28pt, align(center + horizon, text(fill: white, weight: "bold", size: 18pt)[G])),
    text(size: 28pt, weight: "bold", tracking: -1pt)[Gacetín],
    text(size: 7.5pt, fill: e.tinta.lighten(35%))[#d.fecha \ #d.edicion])
  v(8pt)
  line(length: 100%, stroke: 0.6pt + e.tinta.lighten(80%))
  v(12pt)
  if d.foto != none {
    block(radius: 8pt, clip: true, foto(50mm))
    v(10pt)
  }
  if principal != none {
    text(size: 7.5pt, weight: "bold", fill: e.acento, upper(principal.fuente))
    v(4pt)
    text(size: 21pt, weight: "bold", tracking: -0.4pt, principal.titulo)
  }
  v(1fr)
  for a in resto {
    block(width: 100%, fill: e.tinta.lighten(94%), radius: 6pt, inset: (x: 8pt, y: 6pt), [
      #text(size: 6.5pt, weight: "bold", fill: e.acento, upper(a.fuente)) \
      #v(2pt)
      #text(size: 10pt, weight: "bold", a.titulo)
    ])
    v(4pt)
  }
  align(right, text(size: 7pt, fill: e.tinta.lighten(35%), d.total))
}

#if tema == "noir" { tabloide() } else if tema == "punk" { fanzine() } else if tema == "contemporaneo" { digital() } else { diario() }

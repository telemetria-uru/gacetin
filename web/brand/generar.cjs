// Genera la marca de Gacetín (minimalista) y todos sus derivados. Uso: node brand/generar.cjs
const sharp = require("sharp"), fs = require("fs");
const P = "M392 330 H632 V560 Q632 590 660 606 L760 664 Q824 700 796 762 Q768 820 700 792 L470 694 Q392 660 392 576 Z";
const T = 'transform="translate(512 512) scale(1.12) rotate(-8) translate(-596 -507)"';
const calcetin = (cuerpo, puno) => `<g ${T}><path d="${P}" fill="${cuerpo}"/><rect x="372" y="214" width="280" height="104" rx="30" fill="${puno}"/></g>`;
const fondo = (rx) => `<defs><linearGradient id="b" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#2F5FEA"/><stop offset="1" stop-color="#1D4ED8"/></linearGradient></defs><rect width="1024" height="1024"${rx ? ` rx="${rx}"` : ""} fill="url(#b)"/>`;
const svg = (c) => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" role="img" aria-label="Gacetín"><title>Gacetín</title>${c}</svg>`;
const icono = svg(fondo(228) + calcetin("#fff", "#FFD23F"));
const cuadrado = svg(fondo(0) + calcetin("#fff", "#FFD23F"));
const marca = svg(calcetin("#fff", "#FFD23F"));
const mono = svg(`<mask id="m"><rect width="1024" height="1024" fill="#000"/>${calcetin("#fff", "#fff")}<g ${T}><rect x="360" y="318" width="300" height="14" fill="#000"/></g></mask><rect width="1024" height="1024" fill="#fff" mask="url(#m)"/>`);
const w = (f, s) => fs.writeFileSync(f, s);
w("brand/icon.svg", icono); w("brand/icono-cuadrado.svg", cuadrado); w("brand/mark.svg", marca); w("brand/mono.svg", mono); w("brand/bg.svg", svg(fondo(0)));
w("public/icono.svg", icono); w("public/favicon.svg", icono); w("public/marca.svg", marca);
(async () => {
  const r = (src, n) => sharp(Buffer.from(src), { density: 300 }).resize(n, n).png();
  await r(icono, 32).toFile("public/favicon-32.png"); await r(icono, 48).toFile("public/favicon-48.png");
  await r(cuadrado, 180).toFile("public/apple-touch-icon.png");
  await r(icono, 192).toFile("public/icono-192.png"); await r(icono, 512).toFile("public/icono-512.png");
  await r(marca, 256).toFile("public/icons/calcetin-logo.png");
  const p48 = await r(icono, 48).toBuffer(), h = Buffer.alloc(22);
  h.writeUInt16LE(1, 2); h.writeUInt16LE(1, 4); h[6] = 48; h[7] = 48; h.writeUInt16LE(1, 10); h.writeUInt16LE(32, 12); h.writeUInt32LE(p48.length, 14); h.writeUInt32LE(22, 18);
  w("public/favicon.ico", Buffer.concat([h, p48]));
})();

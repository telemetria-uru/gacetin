//! Convierte el HTML de los feeds en XHTML limpio (lista blanca de etiquetas y atributos).
//! Lo que sale de aquí es XML bien formado: vale para la web y para el EPUB.
use scraper::{Html, Node};

const ALLOWED: &[&str] = &[
    "p", "br", "hr", "h1", "h2", "h3", "h4", "h5", "h6", "blockquote", "pre", "code", "em", "i", "strong", "b",
    "u", "s", "small", "sub", "sup", "mark", "ul", "ol", "li", "dl", "dt", "dd", "a", "img", "figure",
    "figcaption", "table", "thead", "tbody", "tr", "th", "td", "abbr", "cite", "q",
];
const VOID: &[&str] = &["br", "hr", "img"];
/// Se descartan con todo su contenido.
const DROP: &[&str] = &["script", "style", "iframe", "object", "embed", "noscript", "svg", "form", "button", "template"];

fn allowed_attrs(tag: &str) -> &'static [&'static str] {
    match tag {
        "a" => &["href", "title"],
        "img" => &["src", "alt"],
        "abbr" => &["title"],
        "td" | "th" => &["colspan"],
        _ => &[],
    }
}

fn safe_url(u: &str) -> bool {
    let l = u.trim().to_ascii_lowercase();
    l.starts_with("http://") || l.starts_with("https://") || l.starts_with("mailto:") || l.starts_with('#') || l.starts_with('/')
}

fn esc_text(s: &str, out: &mut String) {
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            // caracteres de control no válidos en XML
            c if (c as u32) < 0x20 && c != '\n' && c != '\t' && c != '\r' => {}
            c => out.push(c),
        }
    }
}

fn esc_attr(s: &str, out: &mut String) {
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            c if (c as u32) < 0x20 => out.push(' '),
            c => out.push(c),
        }
    }
}

fn walk(node: ego_tree::NodeRef<Node>, images: bool, out: &mut String) {
    for child in node.children() {
        match child.value() {
            Node::Text(t) => esc_text(t, out),
            Node::Element(el) => {
                let name = el.name();
                if DROP.contains(&name) {
                    continue;
                }
                if !ALLOWED.contains(&name) || (name == "img" && !images) {
                    walk(child, images, out); // se quita la etiqueta, se conserva el contenido
                    continue;
                }
                // Los títulos los pone la plantilla: h1/h2 del feed bajan a h3.
                let tag = if name == "h1" || name == "h2" { "h3" } else { name };
                let mut attrs = String::new();
                let mut has_src = false;
                let mut has_alt = false;
                for (k, v) in el.attrs() {
                    if !allowed_attrs(tag).contains(&k) {
                        continue;
                    }
                    if (k == "href" || k == "src") && !safe_url(v) {
                        continue;
                    }
                    has_src |= k == "src";
                    has_alt |= k == "alt";
                    attrs.push(' ');
                    attrs.push_str(k);
                    attrs.push_str("=\"");
                    esc_attr(v, &mut attrs);
                    attrs.push('"');
                }
                if tag == "img" {
                    if !has_src {
                        continue;
                    }
                    if !has_alt {
                        attrs.push_str(" alt=\"\"");
                    }
                    attrs.push_str(" loading=\"lazy\"");
                }
                if tag == "a" {
                    attrs.push_str(" rel=\"noopener nofollow\"");
                }
                if VOID.contains(&tag) {
                    out.push_str(&format!("<{tag}{attrs}/>"));
                } else {
                    out.push_str(&format!("<{tag}{attrs}>"));
                    walk(child, images, out);
                    out.push_str(&format!("</{tag}>"));
                }
            }
            _ => {}
        }
    }
}

/// HTML del feed → XHTML seguro.
pub fn clean(html: &str, images: bool) -> String {
    let doc = Html::parse_fragment(html);
    let mut out = String::with_capacity(html.len());
    walk(doc.tree.root(), images, &mut out);
    out
}

fn collect_text(node: ego_tree::NodeRef<Node>, out: &mut String) {
    for child in node.children() {
        match child.value() {
            Node::Text(t) => out.push_str(t),
            Node::Element(el) if !DROP.contains(&el.name()) => {
                collect_text(child, out);
                out.push(' ');
            }
            _ => {}
        }
    }
}

/// Texto plano (para entradillas), recortado sin partir palabras.
pub fn text(html: &str, limit: Option<usize>) -> String {
    let doc = Html::parse_fragment(html);
    let mut raw = String::new();
    collect_text(doc.tree.root(), &mut raw);
    let s = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    match limit {
        Some(n) if s.chars().count() > n => {
            let cut: String = s.chars().take(n).collect();
            let cut = cut.rsplit_once(' ').map(|(a, _)| a.to_string()).unwrap_or(cut);
            format!("{cut}…")
        }
        _ => s,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn limpia() {
        let s = clean(r#"<p onclick="x()">hola<script>alert(1)</script><iframe src="https://e"></iframe><a href="javascript:x">x</a><img src="https://i/a.jpg"><br></p><h1>T</h1>"#, true);
        assert_eq!(s, r#"<p>hola<a rel="noopener nofollow">x</a><img src="https://i/a.jpg" alt="" loading="lazy"/><br/></p><h3>T</h3>"#);
        assert_eq!(text("<p>uno <b>dos</b></p><p>tres</p>", None), "uno dos tres");
    }
}

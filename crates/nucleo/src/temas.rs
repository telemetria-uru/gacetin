//! Temas de época e idiomas de la edición EPUB.
use chrono::{DateTime, Local, Locale};

pub const TEMAS: &[&str] = &["clasico", "noir", "punk", "contemporaneo"];
pub const IDIOMAS: &[&str] = &["es", "en", "pt", "fr", "it", "ja", "zh"];

/// Textos del periódico en cada idioma.
pub struct Textos {
    pub lema: &'static str,
    pub portada: &'static str,
    pub amigos: &'static str,
    pub recomendado_por: &'static str,
    pub dicen_otros: &'static str,
    pub lo_recomienda: &'static str,
    pub subrayado_por: &'static str,
    pub original: &'static str,
    pub articulos: &'static str,
    pub indice: &'static str,
    pub vacio: &'static str,
    pub diaria: &'static str,
    pub semanal: &'static str,
    pub mensual: &'static str,
    /// «{tipo} de {nombre}»
    pub de: &'static str,
    pub semana_del: &'static str,
}

pub fn textos(idioma: &str) -> Textos {
    match idioma {
        "en" => Textos {
            lema: "The news from the people you read", portada: "Front page", amigos: "What your friends recommend",
            recomendado_por: "Recommended by", dicen_otros: "What other readers say", lo_recomienda: "recommends it",
            subrayado_por: "Highlighted by", original: "Original:", articulos: "articles", indice: "Contents",
            vacio: "No new articles. Subscribe to more blogs on the web.", diaria: "Daily edition", semanal: "Weekly edition",
            mensual: "Monthly edition", de: "for", semana_del: "Week of",
        },
        "pt" => Textos {
            lema: "As notícias de quem você lê", portada: "Capa", amigos: "O que seus amigos recomendam",
            recomendado_por: "Recomendado por", dicen_otros: "O que dizem outros leitores", lo_recomienda: "recomenda",
            subrayado_por: "Destacado por", original: "Original:", articulos: "artigos", indice: "Índice",
            vacio: "Não há artigos novos. Assine mais blogs na web.", diaria: "Edição diária", semanal: "Edição semanal",
            mensual: "Edição mensal", de: "de", semana_del: "Semana de",
        },
        "fr" => Textos {
            lema: "Les nouvelles des gens que vous lisez", portada: "À la une", amigos: "Ce que recommandent vos amis",
            recomendado_por: "Recommandé par", dicen_otros: "Ce qu'en disent les autres lecteurs", lo_recomienda: "le recommande",
            subrayado_por: "Surligné par", original: "Original :", articulos: "articles", indice: "Sommaire",
            vacio: "Aucun nouvel article. Abonnez-vous à d'autres blogs sur le web.", diaria: "Édition quotidienne",
            semanal: "Édition hebdomadaire", mensual: "Édition mensuelle", de: "de", semana_del: "Semaine du",
        },
        "it" => Textos {
            lema: "Le notizie delle persone che leggi", portada: "Prima pagina", amigos: "Cosa consigliano i tuoi amici",
            recomendado_por: "Consigliato da", dicen_otros: "Cosa dicono gli altri lettori", lo_recomienda: "lo consiglia",
            subrayado_por: "Evidenziato da", original: "Originale:", articulos: "articoli", indice: "Indice",
            vacio: "Nessun nuovo articolo. Iscriviti ad altri blog sul web.", diaria: "Edizione quotidiana",
            semanal: "Edizione settimanale", mensual: "Edizione mensile", de: "di", semana_del: "Settimana del",
        },
        "ja" => Textos {
            lema: "あなたが読む人たちのニュース", portada: "一面", amigos: "友だちのおすすめ", recomendado_por: "おすすめ：",
            dicen_otros: "ほかの読者の声", lo_recomienda: "がおすすめ", subrayado_por: "ハイライト：", original: "元記事：",
            articulos: "本の記事", indice: "目次", vacio: "新しい記事はありません。ウェブでブログを追加してください。",
            diaria: "日刊", semanal: "週刊", mensual: "月刊", de: "—", semana_del: "週：",
        },
        "zh" => Textos {
            lema: "你所阅读之人的新闻", portada: "头版", amigos: "朋友们的推荐", recomendado_por: "推荐者：",
            dicen_otros: "其他读者怎么说", lo_recomienda: "推荐了这篇", subrayado_por: "划线者：", original: "原文：",
            articulos: "篇文章", indice: "目录", vacio: "没有新文章。请在网页上订阅更多博客。", diaria: "日报",
            semanal: "周报", mensual: "月刊", de: "—", semana_del: "本周：",
        },
        _ => Textos {
            lema: "Las noticias de la gente que lees", portada: "Portada", amigos: "Lo que recomiendan tus amigos",
            recomendado_por: "Recomendado por", dicen_otros: "Lo que dicen otros lectores", lo_recomienda: "lo recomienda",
            subrayado_por: "Subrayado por", original: "Original:", articulos: "artículos", indice: "Índice",
            vacio: "No hay artículos nuevos. Suscríbete a más blogs desde la web.", diaria: "Edición diaria",
            semanal: "Edición semanal", mensual: "Edición mensual", de: "de", semana_del: "Semana del",
        },
    }
}

fn locale(idioma: &str) -> Locale {
    match idioma {
        "en" => Locale::en_US,
        "pt" => Locale::pt_BR,
        "fr" => Locale::fr_FR,
        "it" => Locale::it_IT,
        "ja" => Locale::ja_JP,
        "zh" => Locale::zh_CN,
        _ => Locale::es_ES,
    }
}

/// «lunes 23 de noviembre de 2026», «Monday, November 23, 2026», «2026年11月23日 月曜日»…
pub fn fecha_larga(d: &DateTime<Local>, idioma: &str) -> String {
    let patron = match idioma {
        "en" => "%A, %B %-d, %Y",
        "pt" => "%A, %-d de %B de %Y",
        "fr" | "it" => "%A %-d %B %Y",
        "ja" | "zh" => "%Y年%-m月%-d日 %A",
        _ => "%A %-d de %B de %Y",
    };
    d.format_localized(patron, locale(idioma)).to_string()
}

/// «noviembre de 2026» / «November 2026»… (título de la edición mensual)
pub fn mes(d: &DateTime<Local>, idioma: &str) -> String {
    let patron = match idioma {
        "ja" | "zh" => "%Y年%-m月",
        "es" | "pt" => "%B de %Y",
        _ => "%B %Y",
    };
    let s = d.format_localized(patron, locale(idioma)).to_string();
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

pub fn fecha_corta(d: &DateTime<Local>, idioma: &str) -> String {
    let patron = match idioma {
        "en" => "%B %-d, %Y",
        "ja" | "zh" => "%Y年%-m月%-d日",
        _ => "%-d %B %Y",
    };
    d.format_localized(patron, locale(idioma)).to_string()
}

/// Estilo de cada medio para el EPUB: CSS que se añade al base y fuentes que se incrustan.
/// El CSS de cada tema vive en assets/temas/css/<tema>.css.
pub fn estilo(tema: &str) -> (&'static str, Vec<(&'static str, &'static [u8])>) {
    match tema {
        "clasico" => (
            include_str!("../assets/temas/css/clasico.css"),
            vec![],
        ),
        "noir" => (
            include_str!("../assets/temas/css/noir.css"),
            vec![
            ("Anton.ttf", include_bytes!("../assets/temas/Anton.ttf"))
        ],
        ),
        "punk" => (
            include_str!("../assets/temas/css/punk.css"),
            vec![
            ("RubikMonoOne.ttf", include_bytes!("../assets/temas/RubikMonoOne.ttf")),
                ("SpecialElite.ttf", include_bytes!("../assets/temas/SpecialElite.ttf")),
        ],
        ),
        "contemporaneo" => (
            include_str!("../assets/temas/css/contemporaneo.css"),
            vec![],
        ),
        _ => ("", vec![]),
    }
}

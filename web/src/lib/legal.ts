/**
 * Documentos legales de Gacetín, con el mismo modelo que Adviento (LibreTel administra la versión comercial).
 * SON UN BORRADOR: antes de abrir el servicio al público debe revisarlos un abogado.
 * Los datos del responsable llegan por variables de entorno (docker-compose.yml).
 */
export const RESPONSABLE = {
  nombre: process.env.LEGAL_NAME || "[RAZÓN SOCIAL]",
  id: process.env.LEGAL_ID || "[NIT]",
  correo: process.env.LEGAL_EMAIL || "[CORREO DE CONTACTO]",
  direccion: `${process.env.LEGAL_ADDRESS || "[CIUDAD Y DIRECCIÓN]"}, Colombia`,
};
export const LEGAL_ACTUALIZADO = "1 de diciembre de 2026";

export type DocLegal = { id: "terminos" | "privacidad"; titulo: string; secciones: [string, string][] };
const R = RESPONSABLE;

export const TERMINOS: DocLegal = {
  id: "terminos",
  titulo: "Términos y condiciones",
  secciones: [
    ["Quiénes somos", `Gacetín es administrado por ${R.nombre} (${R.id}), ${R.direccion}. Contacto: ${R.correo}. Al crear una cuenta o usar el servicio aceptas estos términos.`],
    ["El servicio", "Gacetín es un lector social de fuentes RSS. Reúne en una portada con aspecto de periódico los artículos de los blogs que eliges, junto con las recomendaciones y subrayados de los lectores que sigues, y te permite descargar ediciones en EPUB o PDF."],
    ["Edad", "Para crear una cuenta o contratar el plan Plus debes ser mayor de edad. Los menores solo pueden usar el servicio con autorización y acompañamiento de su padre, madre o representante."],
    ["Tu cuenta", "Cuida tu contraseña: eres responsable de lo que se haga con tu cuenta. Puedes pedir que la borremos cuando quieras."],
    ["Contenido de terceros", "Los artículos pertenecen a sus autores y se muestran tal como los publican en su feed, con su firma y un enlace al original. Las ediciones EPUB y PDF son para tu uso personal: no las redistribuyas. Si eres autor y no quieres aparecer, consulta la página «Para autores»."],
    ["Lo que publicas", "Tus recomendaciones, notas y subrayados los ven los lectores que te siguen y quienes visitan tu perfil. Siguen siendo tuyos; nos autorizas a almacenarlos y mostrarlos solo para prestar el servicio."],
    ["Usos prohibidos", `No publiques contenido ilegal, de acoso, odio o violencia, que ponga en riesgo a menores o que infrinja derechos de autor, ni uses el servicio para enviar spam o atacar otros sitios. Podemos retirar contenido o cerrar cuentas que incumplan estas reglas. Para reportar un contenido escribe a ${R.correo}.`],
    ["Plan Plus", "El plan Plus añade el envío automático al Kindle, el plugin de KOReader y el PDF por correo. El precio se muestra antes de pagar. El cobro lo hace una pasarela de pago y se renueva al final de cada periodo; puedes cancelarlo desde Ajustes y conservas el plan hasta el final del periodo pagado."],
    ["Derecho de retracto y reversión", "Si eres consumidor en Colombia conservas los derechos del Estatuto del Consumidor (Ley 1480 de 2011), incluidos el retracto y la reversión del pago cuando correspondan. Escríbenos para ejercerlos."],
    ["Disponibilidad y responsabilidad", "Procuramos que el servicio funcione de forma continua, pero puede tener interrupciones o errores. El envío al Kindle depende de servicios de terceros (correo y Amazon) y puede retrasarse. Respondemos en los términos que la ley no permite limitar."],
    ["Autoría", `Gacetín es un software creado por Marcelo Perozo, quien es su titular. ${R.nombre} administra el servicio y su servidor.`],
    ["Cambios y ley aplicable", "Avisaremos en la web de los cambios importantes. Estos términos se rigen por las leyes de la República de Colombia."],
  ],
};

export const PRIVACIDAD: DocLegal = {
  id: "privacidad",
  titulo: "Política de privacidad",
  secciones: [
    ["Responsable", `${R.nombre} (${R.id}), ${R.direccion}. Contacto para datos personales: ${R.correo}. Esta política explica cómo tratamos tus datos, de acuerdo con la Ley 1581 de 2012 y el Decreto 1377 de 2013.`],
    ["Qué datos tratamos", "Tu nombre de usuario y nombre visible, la contraseña (guardada cifrada de forma irreversible), la biografía y la foto de perfil si las añades, las fuentes y lectores que sigues, tus recomendaciones, notas y subrayados, tus ajustes de tema e idioma y registros técnicos del servidor (como la dirección IP). Si activas el envío al Kindle, el correo de tu Kindle; si pides el PDF por correo, la dirección que confirmes. Si contratas Plus, el periodo contratado y los últimos cuatro dígitos de la tarjeta: nunca el número completo."],
    ["Para qué", "Prestar el servicio (tu portada, tus ediciones y sus envíos), mantener la seguridad, gestionar el plan Plus, atender tus solicitudes y cumplir obligaciones legales. No vendemos tus datos ni mostramos publicidad."],
    ["Cookies", "Usamos una única cookie, imprescindible, para mantener tu sesión iniciada. No usamos cookies de seguimiento ni de publicidad."],
    ["Quién ve tu información", "Tus recomendaciones, notas, subrayados y perfil los ven los lectores que te siguen y quienes visitan tu perfil. El resto de tus datos no se muestra a nadie."],
    ["Proveedores", "Cloudflare (acceso seguro a la web), un proveedor de correo para los envíos al Kindle y los PDF, Amazon (entrega en tu Kindle) y una pasarela de pago para el plan Plus. Pueden tratar datos fuera de Colombia; al usar el servicio autorizas esa transferencia. Solo tratan los datos para prestar el servicio. También podemos entregarlos cuando una autoridad lo exija por ley."],
    ["Cuánto tiempo", "Mientras tengas la cuenta. Al borrarla se eliminan tus datos; las copias de seguridad se sobrescriben en su ciclo normal y podemos conservar lo que la ley exija."],
    ["Tus derechos", `Puedes conocer, actualizar, rectificar y suprimir tus datos, pedir prueba de la autorización, revocarla, consultar gratis tu información y presentar quejas ante la Superintendencia de Industria y Comercio. Escribe a ${R.correo}; responderemos en los plazos de ley.`],
    ["Menores", "No buscamos recoger datos de menores sin autorización de su representante. Si ocurre, avísanos para eliminarlos."],
    ["Cambios a esta política", "Si la cambiamos, publicaremos la nueva versión con su fecha de actualización y avisaremos de los cambios importantes."],
  ],
};

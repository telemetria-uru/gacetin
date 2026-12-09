--[[
Gacetín para KOReader: todo lo que hace la web, desde el Kindle.

  · Edición del día (EPUB tipo periódico) y sincronización.
  · Subrayados: se comparten solos al hacerlos (si hay wifi) o al sincronizar.
  · Este artículo: recomendar, cambiar el comentario, quitar, ver lo que dicen otros.
  · Amigos: actividad de la gente que sigues.
  · Lectores: buscar gente, ver perfiles, seguir y dejar de seguir.
  · Fuentes: añadir por URL, quitar, descubrir lo que leen otros.
  · Mi perfil: ver y editar nombre y bio.

La edición es un EPUB donde cada capítulo es un artículo; el título del capítulo
identifica el artículo en el servidor.
]]
local ButtonDialog = require("ui/widget/buttondialog")
local ConfirmBox = require("ui/widget/confirmbox")
local DataStorage = require("datastorage")
local Dispatcher = require("dispatcher")
local DocSettings = require("docsettings")
local InfoMessage = require("ui/widget/infomessage")
local InputDialog = require("ui/widget/inputdialog")
local Menu = require("ui/widget/menu")
local MultiInputDialog = require("ui/widget/multiinputdialog")
local NetworkMgr = require("ui/network/manager")
local TextViewer = require("ui/widget/textviewer")
local UIManager = require("ui/uimanager")
local WidgetContainer = require("ui/widget/container/widgetcontainer")
local http = require("socket.http")
local json = require("json")
local lfs = require("libs/libkoreader-lfs")
local logger = require("logger")
local ltn12 = require("ltn12")
local socket = require("socket")
local socketutil = require("socketutil")
-- Traducciones: el idioma es el que se elige en la web (Ajustes) y se guarda en settings.idioma.
-- Las claves son los textos en español; si falta una traducción se muestra el español.
local ok_i18n, TRADUCCIONES = pcall(require, "gacetin_i18n")
if not ok_i18n then TRADUCCIONES = {} end
local IDIOMAS_OK = { es = true, en = true, pt = true, fr = true, it = true, ja = true, zh = true }
local IDIOMA = "es"
local function setIdioma(codigo)
    if codigo and IDIOMAS_OK[codigo] then IDIOMA = codigo end
end
local function _(texto)
    local tabla = TRADUCCIONES[IDIOMA]
    return tabla and tabla[texto] or texto
end
-- Sin sesión previa se usa el idioma de KOReader (p. ej. «pt_BR» → «pt»)
local function idiomaDeKOReader()
    local l = G_reader_settings:readSetting("language") or ""
    return l:sub(1, 2):lower()
end
local T = require("ffi/util").template

local KEEP_EDITIONS = 10
-- tipo -> nombre visible, prefijo de archivo, formato de fecha (una edición por día/semana/mes)
local TIPOS = {
    dia = { _("del día"), "Gacetín-", "%Y-%m-%d" },
    semana = { _("de la semana"), "Gacetín-semana-", "%Y-S%V" },
    mes = { _("del mes"), "Gacetín-mes-", "%Y-%m" },
}

local Gacetin = WidgetContainer:extend{
    name = "gacetin",
    is_doc_only = false,
}

function Gacetin:init()
    -- El plugin se llamó «myblogs»: si hay ajustes guardados con ese nombre (servidor, token, idioma), se heredan
    self.settings = G_reader_settings:readSetting("gacetin") or G_reader_settings:readSetting("myblogs") or {}
    G_reader_settings:saveSetting("gacetin", self.settings)
    self:loadConfigFile()
    setIdioma(self.settings.idioma or idiomaDeKOReader())
    -- Acción para gestos: Ajustes → Taps y gestos → asignar «Gacetín» a una esquina o deslizamiento
    Dispatcher:registerAction("gacetin_home", {
        category = "none", event = "ShowGacetin", title = _("Gacetín"), general = true,
    })
    self.ui.menu:registerToMainMenu(self)
    self:watchNoteEdits()
    self._ = _
    self:armSchedule()
end

-- Editar una nota ya existente no lanza el evento AnnotationsModified a los plugins
-- (KOReader llama directamente a ReaderAnnotation): se intercepta para compartirla igual.
function Gacetin:watchNoteEdits()
    local annotation = self.ui.annotation
    if not annotation or annotation._gacetin_watch then return end
    local original = annotation.onAnnotationsModified
    local plugin = self
    annotation.onAnnotationsModified = function(ann, ...)
        local result = original(ann, ...)
        plugin:onAnnotationsModified()
        return result
    end
    annotation._gacetin_watch = true
end

-- Portada a pantalla completa (pestaña de ZenOS, gesto o menú)
function Gacetin:onShowGacetin()
    if not self:configured() then
        self:configure()
        return true
    end
    local Home = require("gacetin_home")
    if self.home then UIManager:close(self.home) end
    self.home = Home:new{ plugin = self }
    UIManager:show(self.home)
    return true
end

-- Menú rápido en forma de lista (lo que había antes de la portada)
function Gacetin:showQuickMenu()
    local buttons = {
        { _("Edición del día"), function() self:sync("dia") end },
        { _("Edición de la semana"), function() self:sync("semana") end },
        { _("Edición del mes"), function() self:sync("mes") end },
    }
    if self:isEdition(self:currentFile()) then
        table.insert(buttons, { _("Este artículo: recomendar y comentarios"), function() self:openArticle() end })
    end
    for __, b in ipairs({
        { _("Actividad de mis amigos"), function() self:openActivity() end },
        { _("Lectores"), function() self:openReaders() end },
        { _("Mis fuentes"), function() self:openFeeds() end },
        { _("Mi perfil"), function() self:openMyProfile() end },
    }) do
        table.insert(buttons, b)
    end
    self:choose("Gacetín", buttons)
    return true
end

-- Configuración inicial sin teclear: settings/gacetin.lua con
-- return { server = "https://…", token = "…", days = 2 }
-- Se aplica una sola vez y se renombra; después manda lo que se cambie en «Configurar».
function Gacetin:loadConfigFile()
    -- «gacetin.lua» es el nombre actual; «myblogs.lua» el anterior
    local path
    for _, nombre in ipairs({ "gacetin.lua", "myblogs.lua" }) do
        local candidato = DataStorage:getSettingsDir() .. "/" .. nombre
        if lfs.attributes(candidato, "mode") == "file" then path = candidato break end
    end
    if not path then return end
    local ok, conf = pcall(dofile, path)
    if ok and type(conf) == "table" and conf.server and conf.token then
        self.settings.server = conf.server
        self.settings.token = conf.token
        self.settings.days = tonumber(conf.days) or self.settings.days
        self.settings.username = nil
        G_reader_settings:saveSetting("gacetin", self.settings)
        logger.info("Gacetín: configuración cargada de", path)
        os.rename(path, path .. ".aplicado")
    end
end

function Gacetin:folder()
    local home = G_reader_settings:readSetting("home_dir") or DataStorage:getDataDir()
    local dir = home .. "/Gacetín"
    if lfs.attributes(dir, "mode") ~= "directory" then
        lfs.mkdir(dir)
    end
    return dir
end

function Gacetin:configured()
    return self.settings.server and self.settings.server ~= "" and self.settings.token and self.settings.token ~= ""
end

function Gacetin:notify(text, timeout)
    UIManager:show(InfoMessage:new{ text = text, timeout = timeout })
end

local function urlencode(s)
    return (tostring(s):gsub("[^%w%-_%.~]", function(c) return string.format("%%%02X", string.byte(c)) end))
end

local function short(s, n)
    s = (s or ""):gsub("%s+", " ")
    if #s <= n then return s end
    -- cortar sin partir un carácter UTF-8
    local cut = n
    while cut > 0 and s:byte(cut + 1) and s:byte(cut + 1) >= 0x80 and s:byte(cut + 1) < 0xC0 do cut = cut - 1 end
    return s:sub(1, cut) .. "…"
end

-- ---------- HTTP ----------

-- El json de KOReader decodifica null como una función (verdadera en un «if»): se cambia por nil.
local function strip_nulls(v)
    if type(v) == "function" then return nil end
    if type(v) == "table" then
        for k, x in pairs(v) do v[k] = strip_nulls(x) end
    end
    return v
end

--- Devuelve (datos, código, mensaje_de_error)
function Gacetin:request(method, path, body, sink_path)
    local url = self.settings.server:gsub("/+$", "") .. path
    local headers = { ["Authorization"] = "Bearer " .. self.settings.token }
    local source, sink, chunks, file
    if body then
        local data = json.encode(body)
        headers["Content-Type"] = "application/json"
        headers["Content-Length"] = tostring(#data)
        source = ltn12.source.string(data)
    elseif method == "POST" then
        headers["Content-Length"] = "0"
    end
    chunks = {}
    if sink_path then
        file = io.open(sink_path, "wb")
        sink = ltn12.sink.file(file)
    else
        sink = ltn12.sink.table(chunks)
    end
    socketutil:set_timeout(socketutil.LARGE_BLOCK_TIMEOUT, socketutil.LARGE_TOTAL_TIMEOUT)
    local code = socket.skip(1, http.request{
        url = url, method = method, headers = headers, source = source, sink = sink,
    })
    socketutil:reset_timeout()
    if code ~= 200 then
        logger.warn("Gacetín:", method, url, "->", code)
        if sink_path then os.remove(sink_path) end
        local detail
        local ok, decoded = pcall(json.decode, table.concat(chunks))
        if ok and type(decoded) == "table" and type(decoded.detail) == "string" then detail = decoded.detail end
        return nil, code, detail
    end
    if sink_path then return true, code end
    local ok, decoded = pcall(json.decode, table.concat(chunks))
    return ok and strip_nulls(decoded) or {}, code
end

local function error_text(code, detail)
    if detail then return detail end
    if code == 401 then return _("El token no es válido. Revisa Gacetín → Configurar.") end
    if type(code) ~= "number" then return T(_("No hay conexión con el servidor (%1)."), tostring(code)) end
    return T(_("Error del servidor (%1)."), tostring(code))
end

--- Llamada con red y mensaje de «Cargando…». on_ok recibe los datos.
--- Una vez por sesión se lee el idioma elegido en la web (Ajustes) y se guarda.
function Gacetin:syncIdioma()
    if self._idioma_ok then return end
    self._idioma_ok = true
    local me = self:request("GET", "/api/yo")
    if type(me) == "table" and type(me.tema) == "string" and self.settings.tema ~= me.tema then
        self.settings.tema = me.tema
        G_reader_settings:saveSetting("gacetin", self.settings)
    end
    if type(me) == "table" and type(me.idioma) == "string" then
        setIdioma(me.idioma)
        if self.settings.idioma ~= me.idioma then
            self.settings.idioma = me.idioma
            G_reader_settings:saveSetting("gacetin", self.settings)
        end
    end
end

function Gacetin:call(method, path, body, on_ok, loading_text)
    if not self:configured() then
        self:configure()
        return
    end
    NetworkMgr:runWhenOnline(function()
        self:syncIdioma()
        local msg = InfoMessage:new{ text = loading_text or _("Cargando…") }
        UIManager:show(msg)
        UIManager:forceRePaint()
        local data, code, detail = self:request(method, path, body)
        UIManager:close(msg)
        if data == nil then
            self:notify(error_text(code, detail))
            return
        end
        if on_ok then on_ok(data) end
    end)
end

-- ---------- Pantallas (listas a pantalla completa) ----------

function Gacetin:screen(title, items, replace)
    if replace then UIManager:close(replace) end
    local menu = Menu:new{
        title = title,
        item_table = items,
        covers_fullscreen = true,
        is_borderless = true,
        is_popout = false,
        title_bar_fm_style = true,
    }
    UIManager:show(menu)
    return menu
end

function Gacetin:read(title, text)
    UIManager:show(TextViewer:new{ title = title, text = text, justified = false })
end

function Gacetin:ask(title, hint, initial, ok_text, on_ok)
    local dialog
    dialog = InputDialog:new{
        title = title,
        input = initial or "",
        input_hint = hint,
        allow_newline = false,
        buttons = {{
            { text = _("Cancelar"), id = "close", callback = function() UIManager:close(dialog) end },
            { text = ok_text, is_enter_default = true, callback = function()
                local text = dialog:getInputText()
                UIManager:close(dialog)
                on_ok(text)
            end },
        }},
    }
    UIManager:show(dialog)
    dialog:onShowKeyboard()
end

function Gacetin:choose(title, buttons)
    local dialog
    local rows = {}
    for __, b in ipairs(buttons) do
        table.insert(rows, {{ text = b[1], callback = function()
            UIManager:close(dialog)
            b[2]()
        end }})
    end
    table.insert(rows, {{ text = _("Cancelar"), callback = function() UIManager:close(dialog) end }})
    dialog = ButtonDialog:new{ title = title, buttons = rows }
    UIManager:show(dialog)
end

function Gacetin:confirm(text, ok_text, on_ok)
    UIManager:show(ConfirmBox:new{ text = text, ok_text = ok_text, cancel_text = _("Cancelar"), ok_callback = on_ok })
end

-- Entradas de lista para recomendaciones y subrayados de otros
function Gacetin:socialItems(recs, hls, with_title)
    local items = {}
    for __, r in ipairs(recs or {}) do
        local head = with_title and T(_("%1 recomienda «%2»"), r.name, r.title) or T(_("%1 lo recomienda"), r.name)
        table.insert(items, {
            text = "★ " .. head .. (r.comment ~= "" and r.comment and (": " .. short(r.comment, 60)) or ""),
            callback = function()
                local body = (r.feed and (r.feed .. "\n\n") or "") .. (r.comment ~= "" and r.comment and ("«" .. r.comment .. "»") or _("(sin comentario)"))
                self:read(head, body .. "\n\n— " .. r.name)
            end,
        })
    end
    for __, h in ipairs(hls or {}) do
        table.insert(items, {
            text = "❝ " .. (h.name and (h.name .. ": ") or "") .. short(h.text, 80),
            callback = function()
                local body = "«" .. h.text .. "»"
                if h.note and h.note ~= "" then body = body .. "\n\n" .. _("Nota:") .. " " .. h.note end
                if h.name then body = body .. "\n\n— " .. h.name end
                self:read(h.title or _("Subrayado"), body)
            end,
        })
    end
    return items
end

-- ---------- Subrayados ----------

local function collect(annotations, items)
    for __, a in ipairs(annotations or {}) do
        -- Los marcadores no tienen pos0 ni texto: solo enviamos subrayados.
        if a.pos0 and a.text and a.text ~= "" and a.chapter then
            table.insert(items, { chapter = a.chapter, text = a.text, note = a.note or "" })
        end
    end
end

function Gacetin:isEdition(path)
    return path and path:match("/Gacetín/Gacetín%-[^/]+%.epub$") ~= nil
end

function Gacetin:currentFile()
    return self.ui.document and self.ui.document.file
end

function Gacetin:gatherHighlights(only_current)
    local items = {}
    local current = self:currentFile()
    if self:isEdition(current) and self.ui.annotation then
        collect(self.ui.annotation.annotations, items)
    end
    if only_current then return items end
    for f in lfs.dir(self:folder()) do
        local path = self:folder() .. "/" .. f
        if f:match("%.epub$") and path ~= current and DocSettings:hasSidecarFile(path) then
            collect(DocSettings:open(path):readSetting("annotations"), items)
        end
    end
    return items
end

function Gacetin:sendHighlights(only_current)
    local items = self:gatherHighlights(only_current)
    if #items == 0 then return 0 end
    local res, code, detail = self:request("POST", "/api/subrayados", { items = items })
    if not res then return nil, code, detail end
    return res.guardados or 0
end

-- Al subrayar en una edición: se comparte solo, unos segundos después, si hay wifi.
function Gacetin:onAnnotationsModified()
    if self.settings.auto_send == false or not self:configured() or not self:isEdition(self:currentFile()) then
        return
    end
    if self._send_soon then UIManager:unschedule(self._send_soon) end
    self._send_soon = function()
        self._send_soon = nil
        if not NetworkMgr:isOnline() then return end -- se enviará al sincronizar
        local sent = self:sendHighlights(true)
        if sent and sent > 0 then
            self:notify(_("Subrayado compartido en Gacetín."), 1)
        end
    end
    UIManager:scheduleIn(3, self._send_soon)
end

function Gacetin:onCloseDocument()
    if self._send_soon then
        UIManager:unschedule(self._send_soon)
        self._send_soon = nil
    end
    if self.settings.auto_send ~= false and self:configured() and self:isEdition(self:currentFile())
            and NetworkMgr:isOnline() then
        self:sendHighlights(true)
    end
end

-- ---------- Edición ----------

function Gacetin:pruneOld()
    local files = {}
    for f in lfs.dir(self:folder()) do
        if f:match("^Gacetín%-.+%.epub$") then
            local path = self:folder() .. "/" .. f
            table.insert(files, { path = path, mtime = lfs.attributes(path, "modification") or 0 })
        end
    end
    table.sort(files, function(a, b) return a.mtime > b.mtime end)
    for i = KEEP_EDITIONS + 1, #files do
        local path = files[i].path
        DocSettings:open(path):purge()
        os.remove(path)
    end
end

-- Descarga en segundo plano (la programada): sin ventanas que tapen la lectura,
-- solo un aviso discreto al terminar. Devuelve por callback true/false.
function Gacetin:syncSilent(tipo, done)
    tipo = TIPOS[tipo] and tipo or "dia"
    local nombre, prefijo, formato = TIPOS[tipo][1], TIPOS[tipo][2], TIPOS[tipo][3]
    if not self:configured() then
        if done then done(false) end
        return
    end
    NetworkMgr:runWhenOnline(function()
        self:syncIdioma()
        self:sendHighlights()
        local path = self:folder() .. "/" .. prefijo .. os.date(formato) .. ".epub"
        if lfs.attributes(path, "mode") == "file" then
            -- Ya estaba (la descargaste a mano): no se repite
            if done then done(true) end
            return
        end
        local tmp = path .. ".part"
        local ok, code, detail = self:request("GET", "/api/edicion.epub?tipo=" .. tipo, nil, tmp)
        if not ok then
            logger.warn("Gacetín: descarga programada falló", code, detail)
            self:toast(T(_("Gacetín: no pude descargar la edición %1."), nombre))
            if done then done(false) end
            return
        end
        os.rename(tmp, path)
        self:pruneOld()
        self:toast(T(_("Gacetín: tu edición %1 está lista."), nombre))
        if self.home then self.home:refresh() end
        if done then done(true) end
        if self.settings.programa and self.settings.programa.abrir and not self.ui.document then
            UIManager:scheduleIn(2, function() self:abrir(path) end)
        end
    end)
end

function Gacetin:toast(text)
    local ok, Notification = pcall(require, "ui/widget/notification")
    if ok and Notification.notify then
        Notification:notify(text)
    else
        self:notify(text, 3)
    end
end

function Gacetin:abrir(path)
    if self.home then self.home:onClose() end
    if self:currentFile() == path then return end
    require("apps/reader/readerui"):showReader(path)
end

function Gacetin:sync(tipo, force_new)
    tipo = TIPOS[tipo] and tipo or "dia"
    local nombre, prefijo, formato = TIPOS[tipo][1], TIPOS[tipo][2], TIPOS[tipo][3]
    if not self:configured() then
        self:configure()
        return
    end
    -- Si la edición de este periodo ya está, se abre sin esperar a la red
    local ya = self:folder() .. "/" .. prefijo .. os.date(formato) .. ".epub"
    if not force_new and lfs.attributes(ya, "mode") == "file" and not NetworkMgr:isOnline() then
        self:abrir(ya)
        return
    end
    NetworkMgr:runWhenOnline(function()
        self:syncIdioma()
        local msg = InfoMessage:new{ text = T(_("Gacetín: preparando la edición %1…\n(la de la semana o el mes puede tardar un poco)"), nombre) }
        UIManager:show(msg)
        UIManager:forceRePaint()
        local sent, code, detail = self:sendHighlights()
        if sent == nil then
            UIManager:close(msg)
            self:notify(T(_("No pude enviar los subrayados.\n%1"), error_text(code, detail)))
            return
        end
        local stamp = os.date(formato)
        local path = self:folder() .. "/" .. prefijo .. stamp .. ".epub"
        local exists = lfs.attributes(path, "mode") == "file"
        if exists and not force_new then
            UIManager:close(msg)
            if self:currentFile() == path then
                self:notify(T(_("Subrayados enviados: %1.\nYa estás leyendo la edición %2."), sent, nombre))
            else
                self:notify(T(_("Subrayados enviados: %1.\nAbriendo la edición %2…"), sent, nombre), 2)
                UIManager:scheduleIn(1, function() require("apps/reader/readerui"):showReader(path) end)
            end
            return
        end
        if exists then
            -- Edición nueva del mismo periodo: nombre distinto para no mover los subrayados de la anterior
            path = self:folder() .. "/" .. prefijo .. stamp .. "-" .. os.date("%d%H%M") .. ".epub"
        end
        local tmp = path .. ".part"
        local ok, dcode, ddetail = self:request("GET", "/api/edicion.epub?tipo=" .. tipo, nil, tmp)
        UIManager:close(msg)
        if not ok then
            self:notify(T(_("No pude descargar la edición.\n%1"), error_text(dcode, ddetail)))
            return
        end
        os.rename(tmp, path)
        self:pruneOld()
        self:notify(T(_("Subrayados enviados: %1.\nAbriendo la edición…"), sent), 2)
        UIManager:scheduleIn(1, function() require("apps/reader/readerui"):showReader(path) end)
    end)
end

-- ---------- Fechas y datos para la portada ----------

local DIAS = { "lunes", "martes", "miércoles", "jueves", "viernes", "sábado", "domingo" }
local MESES = { "enero", "febrero", "marzo", "abril", "mayo", "junio", "julio",
                "agosto", "septiembre", "octubre", "noviembre", "diciembre" }

-- Día de la semana con el lunes como 1 (os.date da domingo = 1)
local function diaSemana(t) return ((t.wday + 5) % 7) + 1 end

function Gacetin:fechaLarga(ts)
    local t = os.date("*t", ts)
    return T(_("%1, %2 de %3 de %4"), _(DIAS[diaSemana(t)]), t.day, _(MESES[t.month]), t.year)
end

function Gacetin:fechaCorta(ts)
    local t = os.date("*t", ts)
    return T("%1 %2", t.day, _(MESES[t.month]):sub(1, 3))
end

function Gacetin:quienLee()
    if self.settings.username then return T(_("Edición de @%1"), self.settings.username) end
    return _("Tu edición personal")
end

local function hhmm(h, m) return string.format("%02d:%02d", h or 0, m or 0) end

function Gacetin:progreso(path)
    if not DocSettings:hasSidecarFile(path) then return nil end
    local ds = DocSettings:open(path)
    local summary = ds:readSetting("summary")
    if summary and summary.status == "complete" then return 1 end
    return ds:readSetting("percent_finished")
end

local function textoProgreso(p)
    if not p then return _("Nueva") end
    if p >= 0.99 then return _("Leída") end
    return string.format("%d %%", math.floor(p * 100 + 0.5))
end

local TIPO_DE_PREFIJO = {
    { "^Gacetín%-semana%-", "semana" }, { "^Gacetín%-mes%-", "mes" }, { "^Gacetín%-", "dia" },
}

function Gacetin:ultimasEdiciones(n)
    local files = {}
    for f in lfs.dir(self:folder()) do
        if f:match("^Gacetín%-.+%.epub$") then
            local path = self:folder() .. "/" .. f
            local tipo = "dia"
            for __, par in ipairs(TIPO_DE_PREFIJO) do
                if f:match(par[1]) then tipo = par[2] break end
            end
            table.insert(files, { path = path, tipo = tipo, mtime = lfs.attributes(path, "modification") or 0 })
        end
    end
    table.sort(files, function(a, b) return a.mtime > b.mtime end)
    local out = {}
    for i = 1, math.min(n, #files) do
        local e = files[i]
        local p = self:progreso(e.path)
        table.insert(out, {
            path = e.path,
            titulo = T(_("Edición %1"), TIPOS[e.tipo][1]),
            sub = self:fechaLarga(e.mtime),
            progreso = textoProgreso(p),
            leida = p ~= nil and p >= 0.99,
        })
    end
    return out
end

function Gacetin:estadoEdicion(tipo)
    local t = os.date("*t")
    local titulos = { dia = _("Hoy"), semana = _("Semana"), mes = _("Mes") }
    local periodos = {
        dia = self:fechaCorta(os.time()),
        semana = T(_("semana %1"), tonumber(os.date("%V"))),
        mes = _(MESES[t.month]),
    }
    local path = self:folder() .. "/" .. TIPOS[tipo][2] .. os.date(TIPOS[tipo][3]) .. ".epub"
    local lista = lfs.attributes(path, "mode") == "file"
    local estado
    if lista then
        local p = self:progreso(path)
        estado = "✓ " .. (p and textoProgreso(p) or _("Lista para leer"))
    else
        estado = "↓ " .. _("Descargar")
    end
    return { titulo = titulos[tipo], periodo = periodos[tipo], estado = estado, lista = lista }
end

-- ---------- Descarga programada ----------
-- settings.programa = { activa, tipo, hora, minuto, dia_semana (1 = lunes), dia_mes (1–28),
--                       abrir, desde, ultima }
-- El Kindle no puede despertarse solo: si a la hora elegida está dormido, la descarga
-- se hace en cuanto se despierta (o al arrancar KOReader).

local timer -- uno solo para todo KOReader, aunque se cree otra instancia del plugin

function Gacetin:programa()
    local pr = self.settings.programa
    if type(pr) ~= "table" then
        pr = { activa = false, tipo = "dia", hora = 7, minuto = 0, dia_semana = 1, dia_mes = 1, abrir = false }
        self.settings.programa = pr
    end
    return pr
end

local function toca(pr, ts)
    local t = os.date("*t", ts)
    if pr.tipo == "semana" then return diaSemana(t) == pr.dia_semana end
    if pr.tipo == "mes" then return t.day == pr.dia_mes end
    return true
end

local function momento(pr, now, desplazamiento)
    local t = os.date("*t", now)
    return os.time{ year = t.year, month = t.month, day = t.day + desplazamiento,
                    hour = pr.hora, min = pr.minuto, sec = 0 }
end

function Gacetin:proxima(now)
    local pr = self:programa()
    for i = 0, 62 do
        local ts = momento(pr, now, i)
        if ts > now and toca(pr, ts) then return ts end
    end
end

function Gacetin:anterior(now)
    local pr = self:programa()
    for i = 0, 62 do
        local ts = momento(pr, now, -i)
        if ts <= now and toca(pr, ts) then return ts end
    end
end

function Gacetin:guardar()
    G_reader_settings:saveSetting("gacetin", self.settings)
end

function Gacetin:armSchedule()
    if timer then
        UIManager:unschedule(timer)
        timer = nil
    end
    local pr = self:programa()
    if not (pr.activa and self:configured()) then return end
    local now = os.time()
    local pendiente = self:anterior(now)
    local hecho = math.max(pr.ultima or 0, pr.desde or 0)
    local espera
    if pendiente and pendiente > hecho then
        espera = 10 -- se perdió (Kindle dormido o apagado): ahora mismo
    else
        local prox = self:proxima(now)
        if not prox then return end
        espera = prox - now
    end
    timer = function()
        timer = nil
        self:runScheduled()
    end
    UIManager:scheduleIn(math.max(espera, 1), timer)
    logger.info("Gacetín: descarga programada dentro de", espera, "s")
end

function Gacetin:runScheduled()
    local pr = self:programa()
    pr.ultima = os.time()
    self:guardar()
    self:armSchedule()
    self:syncSilent(pr.tipo)
end

function Gacetin:onResume()
    self:armSchedule()
end

function Gacetin:onSuspend()
    if timer then
        UIManager:unschedule(timer)
        timer = nil
    end
end

local function cuando(self, ts)
    local hoy = os.date("*t")
    local t = os.date("*t", ts)
    local manana = os.date("*t", os.time() + 86400)
    local h = hhmm(t.hour, t.min)
    if t.year == hoy.year and t.yday == hoy.yday then return T(_("hoy a las %1"), h) end
    if t.year == manana.year and t.yday == manana.yday then return T(_("mañana a las %1"), h) end
    return T(_("el %1 %2 de %3 a las %4"), _(DIAS[diaSemana(t)]), t.day, _(MESES[t.month]), h)
end

function Gacetin:textoRegla(pr)
    local h = hhmm(pr.hora, pr.minuto)
    if pr.tipo == "semana" then return T(_("Cada %1 a las %2"), _(DIAS[pr.dia_semana]), h) end
    if pr.tipo == "mes" then return T(_("El día %1 de cada mes a las %2"), pr.dia_mes, h) end
    return T(_("Cada día a las %1"), h)
end

function Gacetin:resumenProgramacion()
    local pr = self:programa()
    if not pr.activa then
        return { activa = false, titulo = _("Sin programar"),
                 detalle = _("Toca para elegir qué edición se descarga sola, el día y la hora.") }
    end
    local prox = self:proxima(os.time())
    return {
        activa = true,
        titulo = self:textoRegla(pr),
        detalle = T(_("Edición %1 · próxima: %2"), TIPOS[pr.tipo][1], prox and cuando(self, prox) or "—"),
    }
end

function Gacetin:openSchedule(home, replace)
    local pr = self:programa()
    local function cambio()
        pr.desde = os.time() -- lo de antes de este cambio no cuenta como pendiente
        self:guardar()
        self:armSchedule()
        if home then home:refresh() end
        self:openSchedule(home, self.schedule_menu)
    end
    local items = {
        {
            text = pr.activa and _("✓ Descarga programada: activada") or _("○ Descarga programada: desactivada"),
            callback = function()
                pr.activa = not pr.activa
                cambio()
            end,
            separator = true,
        },
        {
            text = _("Edición"),
            mandatory = T(_("Edición %1"), TIPOS[pr.tipo][1]),
            callback = function()
                self:choose(_("¿Qué edición se descarga sola?"), {
                    { _("La del día"), function() pr.tipo = "dia" cambio() end },
                    { _("La de la semana"), function() pr.tipo = "semana" cambio() end },
                    { _("La del mes"), function() pr.tipo = "mes" cambio() end },
                })
            end,
        },
    }
    if pr.tipo == "semana" then
        table.insert(items, {
            text = _("Día de la semana"),
            mandatory = _(DIAS[pr.dia_semana]),
            callback = function()
                local botones = {}
                for i, d in ipairs(DIAS) do
                    table.insert(botones, { _(d):gsub("^%l", string.upper), function() pr.dia_semana = i cambio() end })
                end
                self:choose(_("¿Qué día de la semana?"), botones)
            end,
        })
    elseif pr.tipo == "mes" then
        table.insert(items, {
            text = _("Día del mes"),
            mandatory = tostring(pr.dia_mes),
            callback = function()
                local SpinWidget = require("ui/widget/spinwidget")
                UIManager:show(SpinWidget:new{
                    title_text = _("Día del mes"),
                    info_text = _("Del 1 al 28, para que exista en todos los meses."),
                    value = pr.dia_mes, value_min = 1, value_max = 28, value_step = 1, value_hold_step = 7,
                    ok_text = _("Guardar"),
                    callback = function(spin)
                        pr.dia_mes = spin.value
                        cambio()
                    end,
                })
            end,
        })
    end
    table.insert(items, {
        text = _("Hora"),
        mandatory = hhmm(pr.hora, pr.minuto),
        callback = function()
            local DateTimeWidget = require("ui/widget/datetimewidget")
            UIManager:show(DateTimeWidget:new{
                title_text = _("Hora de la descarga"),
                hour = pr.hora, min = pr.minuto,
                ok_text = _("Guardar"),
                callback = function(t)
                    pr.hora, pr.minuto = t.hour, t.min
                    cambio()
                end,
            })
        end,
        separator = true,
    })
    table.insert(items, {
        text = pr.abrir and _("✓ Abrirla al descargarla (si no estás leyendo)") or _("○ Abrirla al descargarla (si no estás leyendo)"),
        callback = function()
            pr.abrir = not pr.abrir
            cambio()
        end,
    })
    table.insert(items, {
        text = _("Descargar ahora para probar"),
        separator = true,
        callback = function()
            self:notify(_("Descargando en segundo plano… te aviso al terminar."), 2)
            self:syncSilent(pr.tipo)
        end,
    })
    if pr.activa then
        local prox = self:proxima(os.time())
        table.insert(items, { text = _("Próxima descarga"), mandatory = prox and cuando(self, prox) or "—",
                              select_enabled = false })
    end
    table.insert(items, {
        text = _("¿Y si el Kindle está dormido?"),
        callback = function()
            self:read(_("Descarga programada"), _("El Kindle no puede despertarse solo. Si a la hora elegida está dormido o apagado, la edición se descarga en cuanto lo despiertes.\n\nNecesita wifi: si está apagado, KOReader lo enciende o te pregunta, según tus ajustes de red."))
        end,
    })
    self.schedule_menu = self:screen(_("Descarga programada"), items, replace)
end

function Gacetin:openSettings(home)
    self:choose(_("Ajustes de Gacetín"), {
        { _("Descarga programada"), function() self:openSchedule(home) end },
        { _("Rehacer una edición (con lo último)"), function()
            self:choose(_("¿Qué edición quieres rehacer?\nSe guarda aparte: la anterior conserva tus subrayados."), {
                { _("Del día"), function() self:sync("dia", true) end },
                { _("De la semana"), function() self:sync("semana", true) end },
                { _("Del mes"), function() self:sync("mes", true) end },
            })
        end },
        { self.settings.auto_send ~= false and _("✓ Compartir subrayados al hacerlos") or _("○ Compartir subrayados al hacerlos"), function()
            self.settings.auto_send = self.settings.auto_send == false
            self:guardar()
        end },
        { _("Enviar todos los subrayados ahora"), function()
            NetworkMgr:runWhenOnline(function()
                local sent, code, detail = self:sendHighlights()
                self:notify(sent and T(_("Subrayados nuevos: %1."), sent) or error_text(code, detail), 3)
            end)
        end },
        { _("Abrir carpeta de ediciones"), function()
            if home then home:onClose() end
            self:openFolder()
        end },
        { _("Tema del periódico"), function() self:openThemes(home) end },
        { _("Servidor y token"), function() self:configure() end },
    })
end

-- Abre la carpeta de ediciones. Con ZenOS se usa su navegación (si no, su pestaña
-- de inicio se queda delante); sin ZenOS, el explorador de KOReader.
function Gacetin:openFolder()
    local dir = self:folder()
    if self.ui.document then
        self.ui:onClose()
        UIManager:nextTick(function() self:openFolderInFileManager(dir) end)
        return
    end
    self:openFolderInFileManager(dir)
end

function Gacetin:openFolderInFileManager(dir)
    local zen_open = rawget(_G, "__ZEN_UI_NAVBAR_OPEN_FOLDER")
    if type(zen_open) == "function" then
        local ok, opened = pcall(zen_open, dir)
        if ok and opened then return end
    end
    local FileManager = require("apps/filemanager/filemanager")
    if FileManager.instance then
        FileManager.instance.file_chooser:changeToPath(dir)
    else
        FileManager:showFiles(dir)
    end
end

-- ---------- Tema del periódico ----------
-- El tema vive en el servidor (lo usa al componer la edición); aquí se guarda una copia
-- para mostrarlo sin red. Los temas son gratis.

local TEMAS_LISTA = {
    { "clasico", "El Diario", "Periódico de gran formato: columnas, filetes y cabecera gótica." },
    { "noir", "El Tabloide", "Prensa popular: titulares gigantes, rojo y negro, cajas apretadas." },
    { "punk", "El Fanzine", "Fotocopia hecha a mano: recortes, cinta y máquina de escribir." },
    { "contemporaneo", "El Digital", "Medio nativo digital: tarjetas, feed y modo oscuro de verdad." },
}

function Gacetin:nombreTema(id)
    id = id or self.settings.tema or "clasico"
    for __, t in ipairs(TEMAS_LISTA) do
        if t[1] == id then return _(t[2]) end
    end
    return _("El Diario")
end

function Gacetin:openThemes(home, replace)
    local actual = self.settings.tema or "clasico"
    local items = {}
    for __, t in ipairs(TEMAS_LISTA) do
        local elegido = t[1] == actual
        table.insert(items, {
            text = (elegido and "● " or "○ ") .. _(t[2]),
            mandatory = elegido and _("actual") or nil,
            callback = function()
                if elegido then return end
                self:call("POST", "/api/ajustes", { tema = t[1] }, function()
                    self.settings.tema = t[1]
                    self:guardar()
                    if home then home:refresh() end
                    self:openThemes(home, self.themes_menu)
                    self:confirm(T(_("Tema cambiado a «%1».\n\n¿Rehago la edición de hoy con el nuevo tema? La anterior se conserva con tus subrayados."), _(t[2])),
                        _("Rehacer"), function()
                            if self.themes_menu then UIManager:close(self.themes_menu) end
                            if home then home:onClose() end
                            self:sync("dia", true)
                        end)
                end, _("Guardando…"))
            end,
        })
        table.insert(items, { text = "    " .. _(t[3]), select_enabled = false, separator = true })
    end
    self.themes_menu = self:screen(_("Tema del periódico"), items, replace)
    -- Por si se cambió en la web: se lee el tema actual y se repinta si difiere
    if not replace and self:configured() and NetworkMgr:isOnline() then
        UIManager:nextTick(function()
            local me = self:request("GET", "/api/yo")
            if type(me) == "table" and type(me.tema) == "string" and me.tema ~= self.settings.tema then
                self.settings.tema = me.tema
                self:guardar()
                if home then home:refresh() end
                self:openThemes(home, self.themes_menu)
            end
        end)
    end
end

-- ---------- Este artículo ----------

function Gacetin:currentChapter()
    if not (self.ui.document and self.ui.toc) then return nil end
    local page = self.ui.paging and self.ui.view.state.page or self.ui.document:getCurrentPage()
    return self.ui.toc:getTocTitleByPage(page)
end

-- Títulos de capítulo que NO son artículos (portada e índice de la edición, en todos los idiomas)
local NO_ARTICULO = {
    ["Portada"] = true, ["Front page"] = true, ["Capa"] = true, ["À la une"] = true, ["Prima pagina"] = true,
    ["一面"] = true, ["头版"] = true,
    ["Índice"] = true, ["Contents"] = true, ["Sommaire"] = true, ["Indice"] = true, ["目次"] = true, ["目录"] = true,
}

function Gacetin:openArticle(replace)
    local chapter = self:currentChapter()
    if not chapter or chapter == "" or NO_ARTICULO[chapter] then
        self:notify(_("Ve a un artículo de la edición (no la portada) y vuelve a intentarlo."))
        return
    end
    self:call("GET", "/api/articulo?titulo=" .. urlencode(chapter), nil, function(a)
        local items = {}
        if a.recomendado then
            table.insert(items, {
                text = _("✓ Lo recomiendas") .. (a.mi_comentario ~= "" and (": " .. short(a.mi_comentario, 50)) or ""),
                callback = function()
                    self:choose(_("Tu recomendación"), {
                        { _("Cambiar el comentario"), function() self:recommend(chapter, a.mi_comentario, function() self:openArticle(self.article_menu) end) end },
                        { _("Quitar la recomendación"), function()
                            self:call("POST", "/api/no-recomendar", { chapter = chapter }, function()
                                self:notify(_("Recomendación quitada."), 2)
                                self:openArticle(self.article_menu)
                            end)
                        end },
                    })
                end,
            })
        else
            table.insert(items, {
                text = _("★ Recomendar a mis seguidores…"),
                callback = function() self:recommend(chapter, "", function() self:openArticle(self.article_menu) end) end,
            })
        end
        table.insert(items, {
            text = _("Compartir mis subrayados de este artículo ahora"),
            separator = true,
            callback = function()
                self:call("POST", "/api/subrayados", { items = self:gatherHighlights(true) }, function(r)
                    self:notify(T(_("Subrayados nuevos: %1."), r.guardados or 0), 2)
                end, _("Enviando…"))
            end,
        })
        local social = self:socialItems(a.recs, a.hls, false)
        if #social == 0 then
            table.insert(items, { text = _("Nadie más ha recomendado ni subrayado este artículo."), select_enabled = false })
        end
        for __, it in ipairs(social) do table.insert(items, it) end
        self.article_menu = self:screen(a.title, items, replace)
    end)
end

function Gacetin:recommend(chapter, initial, after)
    self:ask(T(_("Recomendar «%1»"), short(chapter, 40)), _("¿Por qué vale la pena? (opcional)"), initial,
        _("Recomendar"), function(comment)
            self:call("POST", "/api/recomendar", { chapter = chapter, comment = comment }, function()
                self:notify(_("Recomendado a tus seguidores."), 2)
                if after then after() end
            end, _("Enviando…"))
        end)
end

-- ---------- Amigos ----------

function Gacetin:openActivity(replace)
    self:call("GET", "/api/actividad", nil, function(d)
        local items = self:socialItems(d.recs, d.hls, true)
        if #items == 0 then
            items = {{ text = _("Aún no hay actividad. Sigue a otros lectores desde «Lectores»."),
                       callback = function() self:openReaders() end }}
        end
        self.activity_menu = self:screen(_("Actividad de tus amigos"), items, replace)
    end)
end

-- ---------- Lectores y perfiles ----------

function Gacetin:follow(username, follow, after)
    self:call("POST", (follow and "/api/seguir/" or "/api/dejar/") .. urlencode(username), nil, function()
        self:notify(follow and _("Ahora lo sigues.") or _("Ya no lo sigues."), 1)
        if after then after() end
    end, _("Guardando…"))
end

function Gacetin:openReaders(replace, query)
    local path = "/api/lectores" .. (query and query ~= "" and ("?q=" .. urlencode(query)) or "")
    self:call("GET", path, nil, function(people)
        local items = {{
            text = query and query ~= "" and T(_("Buscar otra vez (ahora: «%1»)…"), query) or _("Buscar lector…"),
            separator = true,
            callback = function()
                self:ask(_("Buscar lectores"), _("Nombre, usuario o algo de su bio"), query or "", _("Buscar"), function(q)
                    self:openReaders(self.readers_menu, q)
                end)
            end,
        }}
        for __, p in ipairs(people) do
            table.insert(items, {
                text = p.display_name .. "  @" .. p.username,
                mandatory = p.sigo and _("siguiendo") or T(_("%1 seg."), p.seguidores),
                callback = function()
                    self:choose(p.display_name .. (p.bio ~= "" and ("\n" .. short(p.bio, 120)) or ""), {
                        { _("Ver perfil"), function() self:openProfile(p.username) end },
                        { p.sigo and _("Dejar de seguir") or _("Seguir"), function()
                            self:follow(p.username, not p.sigo, function() self:openReaders(self.readers_menu, query) end)
                        end },
                    })
                end,
            })
        end
        if #items == 1 then
            table.insert(items, { text = query and query ~= "" and T(_("Nadie coincide con «%1»."), query)
                or _("Todavía no hay otros lectores. Invita a alguien a crear su cuenta."), select_enabled = false })
        end
        local title = query and query ~= "" and T(_("Lectores · «%1»"), query) or _("Lectores")
        self.readers_menu = self:screen(title, items, replace)
    end)
end

function Gacetin:openProfile(username, replace)
    self:call("GET", "/api/u/" .. urlencode(username), nil, function(p)
        local items = {}
        if p.bio ~= "" then
            table.insert(items, { text = short(p.bio, 90), callback = function() self:read(p.display_name, p.bio) end })
        end
        if p.es_yo then
            self.settings.username = p.username
            table.insert(items, {
                text = _("Editar mi nombre y bio…"),
                callback = function() self:editProfile(p, function() self:openProfile(username, self.profile_menu) end) end,
            })
        else
            table.insert(items, {
                text = p.sigo and _("✓ Siguiendo · dejar de seguir") or _("Seguir"),
                callback = function()
                    self:follow(p.username, not p.sigo, function() self:openProfile(username, self.profile_menu) end)
                end,
            })
        end
        local recs = {}
        for __, r in ipairs(p.recs) do
            table.insert(recs, { name = p.display_name, title = r.title, feed = r.feed, comment = r.comment })
        end
        local hls = {}
        for __, h in ipairs(p.hls) do
            table.insert(hls, { title = h.title, text = h.text, note = h.note })
        end
        table.insert(items, {
            text = T(_("Recomienda (%1)"), #recs),
            callback = function()
                local list = self:socialItems(recs, nil, true)
                if #list == 0 then list = {{ text = _("Nada todavía."), select_enabled = false }} end
                self:screen(T(_("Recomendaciones de %1"), p.display_name), list)
            end,
        })
        table.insert(items, {
            text = T(_("Subrayados (%1)"), #hls),
            callback = function()
                local list = self:socialItems(nil, hls, false)
                if #list == 0 then list = {{ text = _("Nada todavía."), select_enabled = false }} end
                self:screen(T(_("Subrayados de %1"), p.display_name), list)
            end,
        })
        table.insert(items, {
            text = T(_("Lee (%1 fuentes)"), #p.lee),
            callback = function()
                local list = {}
                for __, f in ipairs(p.lee) do
                    table.insert(list, {
                        text = f.title or "?",
                        callback = p.es_yo and nil or function()
                            self:confirm(T(_("¿Suscribirte a «%1»?"), f.title), _("Suscribirme"), function()
                                self:call("POST", "/api/fuentes/" .. f.id .. "/seguir", nil, function()
                                    self:notify(_("Suscrito. Saldrá en tu próxima edición."), 2)
                                end)
                            end)
                        end,
                    })
                end
                self:screen(T(_("Lo que lee %1"), p.display_name), list)
            end,
        })
        self.profile_menu = self:screen(T(_("%1  ·  %2 seguidores"), p.display_name, p.seguidores), items, replace)
    end)
end

function Gacetin:openMyProfile()
    if self.settings.username then
        self:openProfile(self.settings.username)
        return
    end
    self:call("GET", "/api/yo", nil, function(me)
        self.settings.username = me.username
        G_reader_settings:saveSetting("gacetin", self.settings)
        self:openProfile(me.username)
    end)
end

function Gacetin:editProfile(p, after)
    local dialog
    dialog = MultiInputDialog:new{
        title = _("Mi perfil"),
        fields = {
            { description = _("Nombre visible"), text = p.display_name, hint = _("Tu nombre") },
            { description = _("Bio (máx. 280)"), text = p.bio, hint = _("Qué lees, qué escribes…") },
        },
        buttons = {{
            { text = _("Cancelar"), id = "close", callback = function() UIManager:close(dialog) end },
            { text = _("Guardar"), is_enter_default = true, callback = function()
                local f = dialog:getFields()
                UIManager:close(dialog)
                self:call("POST", "/api/perfil", { display_name = f[1] or "", bio = f[2] or "" }, function()
                    self:notify(_("Perfil guardado."), 1)
                    if after then after() end
                end, _("Guardando…"))
            end },
        }},
    }
    UIManager:show(dialog)
    dialog:onShowKeyboard()
end

-- ---------- Fuentes ----------

function Gacetin:openFeeds(replace)
    self:call("GET", "/api/fuentes", nil, function(d)
        local items = {
            { text = _("+ Añadir un blog (su web o su feed)…"), callback = function()
                self:ask(_("Dirección del blog"), "blog.ejemplo.com", "", _("Suscribirme"), function(url)
                    if url == "" then return end
                    self:call("POST", "/api/fuentes", { url = url }, function(r)
                        self:notify(T(_("Suscrito a «%1». Saldrá en tu próxima edición."), r.title), 3)
                        self:openFeeds(self.feeds_menu)
                    end, _("Buscando el feed…"))
                end)
            end },
            { text = T(_("Descubrir: lo que leen otros (%1)"), #d.populares), separator = true, callback = function()
                local list = {}
                for __, f in ipairs(d.populares) do
                    table.insert(list, {
                        text = f.title or f.url,
                        mandatory = T(_("%1 lect."), f.lectores),
                        callback = function()
                            self:confirm(T(_("¿Suscribirte a «%1»?"), f.title or f.url), _("Suscribirme"), function()
                                self:call("POST", "/api/fuentes/" .. f.id .. "/seguir", nil, function()
                                    self:notify(_("Suscrito. Saldrá en tu próxima edición."), 2)
                                    self:openFeeds(self.feeds_menu)
                                end)
                            end)
                        end,
                    })
                end
                if #list == 0 then list = {{ text = _("No hay fuentes nuevas que descubrir."), select_enabled = false }} end
                self:screen(_("Lo que leen otros"), list)
            end },
        }
        for __, f in ipairs(d.mias) do
            table.insert(items, {
                text = (f.last_error and "⚠ " or "") .. (f.title or f.url)
                    .. ((f.ocultar_video or f.ocultar_audio) and "  ⦸" or ""),
                mandatory = T(_("%1 art."), f.n),
                callback = function()
                    local filtros = {}
                    if f.ocultar_video then table.insert(filtros, _("sin video")) end
                    if f.ocultar_audio then table.insert(filtros, _("sin audio")) end
                    local estado = #filtros > 0 and ("\n" .. T(_("Filtros: %1"), table.concat(filtros, ", "))) or ""
                    local function save(video, audio, texto)
                        self:call("POST", "/api/fuentes/" .. f.id .. "/filtros", { video = video, audio = audio }, function()
                            self:notify(texto, 2)
                            self:openFeeds(self.feeds_menu)
                        end, _("Guardando…"))
                    end
                    self:choose((f.title or "") .. "\n" .. f.url .. estado, {
                        { f.ocultar_video and T(_("Volver a mostrar posts con video (%1)"), f.n_video)
                                          or T(_("Ocultar posts con video (%1)"), f.n_video), function()
                            save(not f.ocultar_video, f.ocultar_audio,
                                f.ocultar_video and _("Se mostrarán los posts con video.") or _("Ya no verás posts con video de esta fuente."))
                        end },
                        { f.ocultar_audio and T(_("Volver a mostrar posts con audio (%1)"), f.n_audio)
                                          or T(_("Ocultar posts con audio o podcast (%1)"), f.n_audio), function()
                            save(f.ocultar_video, not f.ocultar_audio,
                                f.ocultar_audio and _("Se mostrarán los posts con audio.") or _("Ya no verás posts con audio de esta fuente."))
                        end },
                        { _("Dejar de seguir esta fuente"), function()
                            self:confirm(T(_("¿Dejar de seguir «%1»?"), f.title or f.url), _("Dejar de seguir"), function()
                                self:call("POST", "/api/fuentes/" .. f.id .. "/quitar", nil, function()
                                    self:notify(_("Fuente quitada."), 1)
                                    self:openFeeds(self.feeds_menu)
                                end)
                            end)
                        end },
                    })
                end,
            })
        end
        self.feeds_menu = self:screen(T(_("Mis fuentes (%1)"), #d.mias), items, replace)
    end)
end

-- ---------- Configuración ----------

function Gacetin:configure()
    local dialog
    dialog = MultiInputDialog:new{
        title = _("Configurar Gacetín"),
        fields = {
            { description = _("Servidor"), text = self.settings.server or "", hint = "https://gacetin.ejemplo.com" },
            { description = _("Token (lo ves en la web, sección Kindle)"), text = self.settings.token or "", hint = "token" },
        },
        buttons = {{
            { text = _("Cancelar"), id = "close", callback = function() UIManager:close(dialog) end },
            { text = _("Guardar y probar"), is_enter_default = true, callback = function()
                local f = dialog:getFields()
                UIManager:close(dialog)
                self.settings.server = (f[1] or ""):gsub("%s", "")
                self.settings.token = (f[2] or ""):gsub("%s", "")
                self.settings.username = nil
                G_reader_settings:saveSetting("gacetin", self.settings)
                self:call("GET", "/api/yo", nil, function(me)
                    self.settings.username = me.username
                    if type(me.idioma) == "string" then
                        setIdioma(me.idioma)
                        self.settings.idioma = me.idioma
                    end
                    G_reader_settings:saveSetting("gacetin", self.settings)
                    self:notify(T(_("Conectado como %1."), me.display_name), 3)
                end, _("Probando…"))
            end },
        }},
    }
    UIManager:show(dialog)
    dialog:onShowKeyboard()
end

function Gacetin:addToMainMenu(menu_items)
    menu_items.gacetin = {
        text = _("Gacetín"),
        sorting_hint = "tools",
        sub_item_table = {
            { text = _("Portada de Gacetín"), callback = function() self:onShowGacetin() end },
            { text = _("Descarga programada"), separator = true, callback = function() self:openSchedule() end },
            { text = _("Edición del día"), callback = function() self:sync("dia") end },
            { text = _("Edición de la semana"), callback = function() self:sync("semana") end },
            { text = _("Edición del mes"), callback = function() self:sync("mes") end },
            {
                text = _("Rehacer una edición (con lo último)"),
                separator = true,
                callback = function()
                    self:choose(_("¿Qué edición quieres rehacer?\nSe guarda aparte: la anterior conserva tus subrayados."), {
                        { _("Del día"), function() self:sync("dia", true) end },
                        { _("De la semana"), function() self:sync("semana", true) end },
                        { _("Del mes"), function() self:sync("mes", true) end },
                    })
                end,
            },
            {
                text = _("Este artículo: recomendar y comentarios"),
                enabled_func = function() return self:isEdition(self:currentFile()) end,
                callback = function() self:openArticle() end,
            },
            { text = _("Actividad de mis amigos"), callback = function() self:openActivity() end },
            { text = _("Lectores: buscar y seguir"), callback = function() self:openReaders() end },
            { text = _("Mis fuentes"), callback = function() self:openFeeds() end },
            { text = _("Mi perfil"), callback = function() self:openMyProfile() end, separator = true },
            {
                text = _("Compartir subrayados al hacerlos"),
                checked_func = function() return self.settings.auto_send ~= false end,
                callback = function()
                    self.settings.auto_send = self.settings.auto_send == false
                    G_reader_settings:saveSetting("gacetin", self.settings)
                end,
            },
            {
                text = _("Enviar todos los subrayados ahora"),
                callback = function()
                    NetworkMgr:runWhenOnline(function()
                        local sent, code, detail = self:sendHighlights()
                        self:notify(sent and T(_("Subrayados nuevos: %1."), sent) or error_text(code, detail), 3)
                    end)
                end,
            },
            {
                text = _("Abrir carpeta de ediciones"),
                callback = function() self:openFolder() end,
            },
            {
                text_func = function() return T(_("Tema del periódico: %1"), self:nombreTema()) end,
                callback = function() self:openThemes() end,
            },
            { text = _("Configurar"), keep_menu_open = true, callback = function() self:configure() end },
        },
    }
end

return Gacetin

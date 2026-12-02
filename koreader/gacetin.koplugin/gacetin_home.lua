--[[
Portada de Gacetín: pantalla completa con aspecto de periódico.

  · Cabecera con el nombre y la fecha de hoy.
  · Tarjetas Hoy / Semana / Mes: descargan o abren la edición de cada periodo.
  · Tarjeta de descarga programada.
  · Últimas ediciones guardadas, con lo que llevas leído.
  · Comunidad: amigos, lectores, fuentes y perfil.

Se abre desde la pestaña de ZenOS, un gesto o el menú (acción «gacetin_home»).
]]
local Blitbuffer = require("ffi/blitbuffer")
local Button = require("ui/widget/button")
local CenterContainer = require("ui/widget/container/centercontainer")
local Device = require("device")
local DocSettings = require("docsettings")
local Font = require("ui/font")
local FrameContainer = require("ui/widget/container/framecontainer")
local Geom = require("ui/geometry")
local GestureRange = require("ui/gesturerange")
local HorizontalGroup = require("ui/widget/horizontalgroup")
local HorizontalSpan = require("ui/widget/horizontalspan")
local InputContainer = require("ui/widget/container/inputcontainer")
local LeftContainer = require("ui/widget/container/leftcontainer")
local LineWidget = require("ui/widget/linewidget")
local OverlapGroup = require("ui/widget/overlapgroup")
local RightContainer = require("ui/widget/container/rightcontainer")
local Size = require("ui/size")
local TextBoxWidget = require("ui/widget/textboxwidget")
local TextWidget = require("ui/widget/textwidget")
local UIManager = require("ui/uimanager")
local VerticalGroup = require("ui/widget/verticalgroup")
local VerticalSpan = require("ui/widget/verticalspan")
local Screen = Device.screen

local Home = InputContainer:extend{
    plugin = nil, -- instancia de Gacetin (textos, acciones y datos)
}

-- Zona que se puede tocar y que se invierte un instante al tocarla
local Tap = InputContainer:extend{ callback = nil }

function Tap:init()
    self.dimen = Geom:new{ w = self[1]:getSize().w, h = self[1]:getSize().h }
    self.ges_events = {
        TapArea = { GestureRange:new{ ges = "tap", range = function() return self.dimen end } },
    }
end

function Tap:onTapArea()
    if self.callback then self.callback() end
    return true
end

-- Fuentes: serif para la cabecera y los titulares, sans para lo demás
local function serif(size, bold)
    return Font:getFace(bold and "NotoSerif-Bold.ttf" or "NotoSerif-Regular.ttf", size)
end
local function sans(size, bold)
    return Font:getFace(bold and "NotoSans-Bold.ttf" or "NotoSans-Regular.ttf", size)
end

-- string.upper no conoce las letras con tilde
local ACENTOS = { ["á"] = "Á", ["é"] = "É", ["í"] = "Í", ["ó"] = "Ó", ["ú"] = "Ú", ["ñ"] = "Ñ", ["ü"] = "Ü",
                  ["à"] = "À", ["è"] = "È", ["ç"] = "Ç", ["ã"] = "Ã", ["õ"] = "Õ", ["â"] = "Â", ["ê"] = "Ê", ["ô"] = "Ô" }
local function mayus(s)
    s = s:upper()
    for min, may in pairs(ACENTOS) do s = s:gsub(min, may) end
    return s
end

local GRAY = Blitbuffer.COLOR_DARK_GRAY
local LIGHT = Blitbuffer.COLOR_LIGHT_GRAY

function Home:init()
    local _ = self.plugin._
    -- En la biblioteca de ZenOS se deja a la vista su barra de pestañas (la portada es
    -- una pestaña más). Leyendo un libro no hay barra: pantalla completa.
    local nav_h = 0
    if not self.plugin.ui.document then
        nav_h = tonumber(rawget(_G, "__ZEN_UI_NAVBAR_HEIGHT")) or 0
    end
    self.dimen = Geom:new{ x = 0, y = 0, w = Screen:getWidth(), h = Screen:getHeight() - nav_h }
    self.covers_fullscreen = nav_h == 0
    if Device:hasKeys() then
        self.key_events = { Close = { { Device.input.group.Back } } }
    end
    self.ges_events = {
        SwipeClose = { GestureRange:new{ ges = "swipe", range = self.dimen } },
    }
    if nav_h > 0 then
        -- Tocar otra pestaña: la portada se va y el toque sigue hasta la barra
        local barra = Geom:new{ x = 0, y = self.dimen.h, w = self.dimen.w, h = nav_h }
        self.ges_events.TapNavbar = { GestureRange:new{ ges = "tap", range = barra } }
        self.ges_events.HoldNavbar = { GestureRange:new{ ges = "hold", range = barra } }
    end
    self.pad = Screen:scaleBySize(22)
    self.inner = self.dimen.w - 2 * self.pad
    self.gap = Screen:scaleBySize(12)
    self:build(_)
end

function Home:rule(thickness, color)
    return LineWidget:new{
        dimen = Geom:new{ w = self.inner, h = thickness },
        background = color or Blitbuffer.COLOR_BLACK,
    }
end

function Home:label(text)
    -- Rótulo de sección: versalitas con una línea fina debajo
    return VerticalGroup:new{
        align = "left",
        VerticalSpan:new{ width = Screen:scaleBySize(18) },
        TextWidget:new{ text = mayus(text), face = sans(13, true), fgcolor = GRAY },
        VerticalSpan:new{ width = Screen:scaleBySize(5) },
        self:rule(Size.line.thin, LIGHT),
        VerticalSpan:new{ width = Screen:scaleBySize(10) },
    }
end

function Home:card(width, height, content, callback, opts)
    opts = opts or {}
    local frame = FrameContainer:new{
        width = width,
        height = height,
        bordersize = opts.border or Size.border.thick,
        radius = Size.radius.window,
        padding = Screen:scaleBySize(12),
        background = Blitbuffer.COLOR_WHITE,
        content,
    }
    return Tap:new{ callback = callback, frame }
end

function Home:build(_)
    local p = self.plugin
    local W = self.inner
    local body = VerticalGroup:new{ align = "left" }

    -- Barra superior: a la izquierda el tema (toca para cambiarlo), a la derecha los ajustes
    local tema_btn = Button:new{
        text = "◐  " .. p:nombreTema(), bordersize = 0, text_font_size = 16, text_font_bold = false,
        padding_h = 0, callback = function() p:openThemes(self) end,
    }
    local settings_btn = Button:new{
        text = _("Ajustes") .. "  ⚙", bordersize = 0, text_font_size = 16, text_font_bold = false,
        padding_h = 0, callback = function() p:openSettings(self) end,
    }
    local top_h = settings_btn:getSize().h
    table.insert(body, OverlapGroup:new{
        dimen = Geom:new{ w = W, h = top_h },
        LeftContainer:new{ dimen = Geom:new{ w = W, h = top_h }, tema_btn },
        RightContainer:new{ dimen = Geom:new{ w = W, h = top_h }, settings_btn },
    })

    -- Cabecera de periódico
    table.insert(body, VerticalSpan:new{ width = Screen:scaleBySize(6) })
    table.insert(body, self:rule(Size.line.thick))
    table.insert(body, VerticalSpan:new{ width = Screen:scaleBySize(10) })
    table.insert(body, CenterContainer:new{
        dimen = Geom:new{ w = W, h = Screen:scaleBySize(78) },
        TextWidget:new{ text = "Gacetín", face = serif(56, true) },
    })
    table.insert(body, CenterContainer:new{
        dimen = Geom:new{ w = W, h = Screen:scaleBySize(26) },
        TextWidget:new{ text = mayus(p:fechaLarga(os.time())) .. "  ·  " .. mayus(p:quienLee()),
                        face = sans(13, false), fgcolor = GRAY, max_width = W },
    })
    table.insert(body, VerticalSpan:new{ width = Screen:scaleBySize(8) })
    table.insert(body, self:rule(Size.line.thin))
    table.insert(body, VerticalSpan:new{ width = Screen:scaleBySize(3) })
    table.insert(body, self:rule(Size.line.thick))

    -- Ediciones: tres tarjetas
    table.insert(body, self:label(_("Tu edición")))
    local cw = math.floor((W - 2 * self.gap) / 3)
    local ch = Screen:scaleBySize(150)
    local row = HorizontalGroup:new{ align = "top" }
    for i, tipo in ipairs({ "dia", "semana", "mes" }) do
        local info = p:estadoEdicion(tipo)
        local inner_w = cw - 2 * Screen:scaleBySize(12) - 2 * Size.border.thick
        local content = VerticalGroup:new{
            align = "left",
            TextWidget:new{ text = info.titulo, face = serif(30, true), max_width = inner_w },
            TextWidget:new{ text = info.periodo, face = sans(14), fgcolor = GRAY, max_width = inner_w },
            VerticalSpan:new{ width = Screen:scaleBySize(16) },
            TextBoxWidget:new{ text = info.estado, face = sans(14, info.lista), width = inner_w },
        }
        table.insert(row, self:card(cw, ch, content, function()
            self:onClose()
            p:sync(tipo)
        end, { border = info.lista and Size.border.thick or Size.border.button }))
        if i < 3 then table.insert(row, HorizontalSpan:new{ width = self.gap }) end
    end
    table.insert(body, row)

    -- Descarga programada
    table.insert(body, self:label(_("Descarga programada")))
    local prog = p:resumenProgramacion()
    local pw = W - 2 * Screen:scaleBySize(12) - 2 * Size.border.thick
    local prog_content = VerticalGroup:new{
        align = "left",
        TextWidget:new{ text = (prog.activa and "⏰  " or "○  ") .. prog.titulo, face = serif(22, true), max_width = pw },
        VerticalSpan:new{ width = Screen:scaleBySize(4) },
        TextBoxWidget:new{ text = prog.detalle, face = sans(15), fgcolor = GRAY, width = pw },
    }
    table.insert(body, self:card(W, nil, prog_content, function() p:openSchedule(self) end,
        { border = prog.activa and Size.border.thick or Size.border.button }))

    -- Este artículo (solo leyendo una edición)
    if p:isEdition(p:currentFile()) then
        table.insert(body, VerticalSpan:new{ width = self.gap })
        table.insert(body, Button:new{
            text = "★  " .. _("Este artículo: recomendar y comentarios"), width = W,
            radius = Size.radius.window, text_font_size = 18,
            callback = function() self:onClose() p:openArticle() end,
        })
    end

    -- Últimas ediciones
    local ultimas = p:ultimasEdiciones(4)
    table.insert(body, self:label(_("Últimas ediciones")))
    if #ultimas == 0 then
        table.insert(body, TextBoxWidget:new{
            text = _("Aún no hay ediciones guardadas. Toca «Hoy» para descargar la primera."),
            face = sans(15), fgcolor = GRAY, width = W,
        })
    end
    for i, e in ipairs(ultimas) do
        local rh = Screen:scaleBySize(54)
        local left = VerticalGroup:new{
            align = "left",
            TextWidget:new{ text = e.titulo, face = serif(19, not e.leida), max_width = math.floor(W * 0.72) },
            TextWidget:new{ text = e.sub, face = sans(13), fgcolor = GRAY, max_width = math.floor(W * 0.72) },
        }
        local right = TextWidget:new{ text = e.progreso, face = sans(15, e.progreso == _("Nueva")) }
        local line = OverlapGroup:new{
            dimen = Geom:new{ w = W, h = rh },
            LeftContainer:new{ dimen = Geom:new{ w = W, h = rh }, left },
            RightContainer:new{ dimen = Geom:new{ w = W, h = rh }, right },
        }
        table.insert(body, Tap:new{ callback = function()
            self:onClose()
            p:abrir(e.path)
        end, FrameContainer:new{ bordersize = 0, padding = 0, line } })
        if i < #ultimas then table.insert(body, self:rule(Size.line.thin, LIGHT)) end
    end

    -- Comunidad: pegada al pie de la página
    local comunidad = VerticalGroup:new{ align = "left", self:label(_("Comunidad")) }
    local bw = math.floor((W - 3 * self.gap) / 4)
    local social = HorizontalGroup:new{}
    for i, b in ipairs({
        { _("Amigos"), function() p:openActivity() end },
        { _("Lectores"), function() p:openReaders() end },
        { _("Fuentes"), function() p:openFeeds() end },
        { _("Perfil"), function() p:openMyProfile() end },
    }) do
        table.insert(social, Button:new{
            text = b[1], width = bw, radius = Size.radius.window, text_font_size = 17,
            bordersize = Size.border.button, callback = b[2],
        })
        if i < 4 then table.insert(social, HorizontalSpan:new{ width = self.gap }) end
    end
    table.insert(comunidad, social)
    local libre = self.dimen.h - Screen:scaleBySize(10) - self.pad
        - body:getSize().h - comunidad:getSize().h
    if libre > 0 then table.insert(body, VerticalSpan:new{ width = libre }) end
    table.insert(body, comunidad)
    body:resetLayout() -- getSize() guardó posiciones sin los dos últimos hijos

    self[1] = FrameContainer:new{
        width = self.dimen.w,
        height = self.dimen.h,
        bordersize = 0,
        padding = self.pad,
        padding_top = Screen:scaleBySize(10),
        background = Blitbuffer.COLOR_WHITE,
        body,
    }
end

-- Vuelve a dibujar con los datos actuales (tras programar, descargar…)
function Home:refresh()
    self:build(self.plugin._)
    UIManager:setDirty(self, "ui")
end

function Home:onShow()
    UIManager:setDirty(self, "full")
    return true
end

function Home:onSwipeClose(_, ges)
    if ges.direction == "south" or ges.direction == "east" then
        self:onClose()
        return true
    end
end

function Home:onTapNavbar()
    UIManager:close(self)
    if self.plugin.home == self then self.plugin.home = nil end
    return false -- no se consume: lo recibe la barra de ZenOS
end
Home.onHoldNavbar = Home.onTapNavbar

function Home:onClose()
    UIManager:close(self, "flashui")
    if self.plugin.home == self then self.plugin.home = nil end
    return true
end

return Home

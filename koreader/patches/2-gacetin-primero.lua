-- Gacetín el primero en la pestaña Herramientas (biblioteca y lectura), en vez de
-- quedar al fondo en «Más herramientas».
for __, name in ipairs({ "ui/elements/reader_menu_order", "ui/elements/filemanager_menu_order" }) do
    local ok, order = pcall(require, name)
    if ok and type(order) == "table" and type(order.tools) == "table" then
        for i = #order.tools, 1, -1 do
            if order.tools[i] == "gacetin" then table.remove(order.tools, i) end
        end
        table.insert(order.tools, 1, "gacetin")
    end
end

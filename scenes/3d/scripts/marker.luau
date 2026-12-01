-- Метка над воротами (10.4): плавает вверх-вниз и крутится, пока ворота закрыты;
-- открыты — опускается ниже. Скрипт двигает предмет сам, записывая me.x, me.y, me.z.

local home = nil

function update(me, hero, dt)
    if home == nil then
        home = me.y
    end
    local gate = scene.find("ворота")
    local open = gate ~= nil and gate.x > 0.5
    local base = if open then home - 0.4 else home
    me.y = base + math.sin(me.time * 2.0) * 0.08
end

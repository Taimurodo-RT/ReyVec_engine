-- Тир (Мт.8/9): ствол сам стреляет лучом по мишеням, раз в 0,1 с. Куда попал луч —
-- scene.hole (выемка с подпалиной); каждый четвёртый выстрел ещё и scene.stain (кровь,
-- грязь или вода рядом с дыркой). Предмет без сплошного материала следа не получает.

local next_shot = 0.0
local n = 0
-- Точки прицела по кругу: x и y мишени, не случайно — кадр одинаковый каждый раз.
local targets = { { -1.0, 1.0 }, { 0.6, 0.8 }, { 2.2, 1.1 } }
local stains = { "blood", "dirt", "water" }
-- Луч в объёме: scene.ray с семью числами (x, y, z, dx, dy, dz, длина). Проверка скриптов
-- в редакторе пока знает только вариант 2D (пять чисел), поэтому имя без проверки (any).
local ray3 = scene.ray :: any

function update(me, hero, dt)
    if me.time < next_shot or n >= 36 then
        return
    end
    next_shot = me.time + 0.1
    local t = targets[(n % 3) + 1]
    local k = math.floor(n / 3)
    local x = t[1] + ((k * 37) % 9 - 4) * 0.06
    local y = t[2] + ((k * 53) % 7 - 3) * 0.06
    n = n + 1
    local dx, dy, dz = x - me.x, y - me.y, -me.z
    local h = ray3(me.x, me.y, me.z, dx, dy, dz, 20)
    if h == nil or h.id == nil then
        return
    end
    scene.hole(h, h.x, h.y, h.z, 0.035, n % 5 == 0)
    if n % 4 == 0 then
        scene.stain(h, h.x + 0.04, h.y - 0.06, h.z, 0.16, stains[(k % 3) + 1])
    end
end

-- Садовник (Кб.8): через 3 секунды после начала по одной клетке растит газон новым
-- рядом за складом, потом так же убирает его, и снова. Скрипт пишет только метку клетки
-- (scene.place / scene.remove), а газон с бордюром сетка блоков раскладывает сама:
-- бордюр обходит каждую новую клетку.

local t = 0
local step = 0
local CELLS = 5

function update(me, hero, dt)
    t = t + dt
    if t < 3 then
        return
    end
    local n = math.floor((t - 3) / 1.5) + 1
    while step < n do
        local k = step % (2 * CELLS)
        if k < CELLS then
            scene.place("газон", 9.0 + k, 0.5, 5.0)
        else
            scene.remove(9.0 + (k - CELLS), 0.5, 5.0)
        end
        step = step + 1
    end
end

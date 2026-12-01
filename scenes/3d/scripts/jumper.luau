-- Прыгучая плита (10.4): когда человечек ближе 1 м к её середине, раз в 1,5 с
-- подбрасывает ближний ящик. Скрипт видит человечка через hero.x, hero.y, hero.z.

local ready = 0

function update(me, hero, dt)
    ready -= dt
    local dx, dz = hero.x - me.x, hero.z - me.z
    if ready > 0 or dx * dx + dz * dz > 1.0 then
        return
    end
    ready = 1.5
    scene.push("ящик", 0, 5, 0)
end

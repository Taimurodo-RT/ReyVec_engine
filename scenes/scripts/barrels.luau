-- Бочкарь (9.10): когда герой ближе «дальности», бросает в него бочку и ждёт «паузу».
-- Бочки — образец «бочка» в файле сцены (spawn без every: тело создаёт только скрипт).

function update(me, hero, dt)
    me.move = 0
    if not me.alive then
        return
    end
    local dx = hero.x - me.x
    if math.abs(dx) > (me.props["дальность"] or 3.0) then
        return
    end
    local dir = if dx > 0 then 1 else -1
    -- Чем дальше герой, тем сильнее бросок.
    scene.spawn("бочка", me.x + dir * 0.17, me.y + 0.12, dir * (1.0 + math.abs(dx) * 0.55), 2.0)
    scene.sound("swing", me.x, me.y)
    wait(me.props["пауза"] or 2.0)
end

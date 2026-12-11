-- Патрульный (Дм.3): ходит туда-сюда, у стены и у обрыва разворачивается. Касание
-- ранит героя (contact у dummy в файле уровня). Самый простой враг демо.

params {
    speed = number(0.35, "Скорость"),
}

function update(me, hero, dt)
    me.dir = me.dir or me.face
    if not me.alive then
        me.move = 0
        return
    end
    if me.wall ~= 0 then
        me.dir = -me.wall
    elseif me.edge ~= 0 then
        me.dir = -me.edge
    end
    me.move = me.dir * me.params.speed
end

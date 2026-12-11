-- Стрелок (Дм.3): стоит, смотрит на героя и, если тот рядом и примерно на одной
-- высоте, стреляет искрой (scene.shoot). Искра летит прямо и гаснет о стену.

params {
    see = number(2.5, "Видит на"),
    every = seconds(1.6, "Выстрел раз в"),
    speed = number(1.8, "Скорость искры"),
}

function update(me, hero, dt)
    me.reload = (me.reload or me.params.every) - dt
    me.move = 0
    if not me.alive then
        return
    end
    local dx = hero.x - me.x
    if math.abs(dx) > me.params.see or math.abs(hero.y - me.y) > 0.35 then
        return
    end
    me.face = if dx < 0 then -1 else 1
    if me.reload <= 0 then
        me.reload = me.params.every
        scene.shoot(me.x + me.face * 0.14, me.y + 0.02, me.face * me.params.speed, 0)
        scene.sound("swing", me.x, me.y, 0.5)
    end
end

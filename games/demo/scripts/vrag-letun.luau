-- Летун (Дм.3): висит в воздухе (fly: true у dummy) и плавно качается. Герой рядом —
-- пикирует на него, коснулся или промахнулся — поднимается обратно на свою высоту.

params {
    see = number(1.4, "Видит на"),
    sway = number(0.5, "Качается на"),
}

function update(me, hero, dt)
    me.home_x = me.home_x or me.x
    me.home_y = me.home_y or me.y
    me.rest = math.max((me.rest or 0) - dt, 0)
    if not me.alive then
        me.move, me.move_y = 0, 0
        return
    end
    local dx, dy = hero.x - me.x, hero.y - me.y
    local diving = me.rest <= 0 and math.abs(dx) < me.params.see and dy < 0 and dy > -1.2
    if me.touching or (diving and me.wall ~= 0) then
        me.rest = 1.5
    end
    local tx, ty
    if diving then
        tx, ty = hero.x, hero.y
    else
        tx = me.home_x + math.sin(me.time * 0.9) * me.params.sway
        ty = me.home_y + math.sin(me.time * 2.1) * 0.05
    end
    local k = if diving then 0.9 else 0.5
    me.move = math.clamp((tx - me.x) * 3, -1, 1) * k
    me.move_y = math.clamp((ty - me.y) * 3, -1, 1) * k
end

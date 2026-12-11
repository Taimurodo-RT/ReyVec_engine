-- Охотник (Дм.3): стоит на месте, пока не увидит героя. Увидел — идёт к нему по
-- платформам (движок сам прыгает и спрыгивает: me.go_x, me.go_y). Герой ушёл далеко —
-- возвращается домой.

params {
    see = number(1.6, "Видит на"),
}

function update(me, hero, dt)
    me.home_x = me.home_x or me.x
    me.home_y = me.home_y or me.y
    if not me.alive then
        me.go_x = nil
        me.move = 0
        return
    end
    local dx, dy = hero.x - me.x, hero.y - me.y
    if math.abs(dx) < me.params.see and math.abs(dy) < 0.8 then
        me.go_x, me.go_y = hero.x, hero.y
    elseif math.abs(me.x - me.home_x) > 0.05 then
        me.go_x, me.go_y = me.home_x, me.home_y
    else
        me.go_x = nil
        me.move = 0
    end
end

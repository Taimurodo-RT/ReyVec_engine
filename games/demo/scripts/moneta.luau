-- Монета демо (Дм.6б): покачивается на месте. Герой коснулся — звон, блёстки, «+1»,
-- и монета пропадает насовсем (до нового входа в уровень). Счёт уровня — game.level.coins.
--
-- me: x, y — где монета; touching — её касается герой; time — время, секунды.
-- Скрипт пишет: y (новое место), hidden (не видна), collected (подобрана: движок
-- один раз даёт звон, блёстки и монету в счёт).

local BOB = 0.02   -- размах покачивания

function update(me, hero, dt)
    if me.taken then
        return
    end
    me.home = me.home or me.y
    me.y = me.home + BOB * math.sin(me.time * 3 + me.x * 5)
    if me.touching then
        me.collected = true
        me.hidden = true
        me.taken = true
    end
end

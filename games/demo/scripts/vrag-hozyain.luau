-- Хозяин горна (Дм.8е): последний враг демо, в зале перед старым мастером.
-- Спит, пока герой не войдёт в зал. Потом по кругу: бежит к герою, прыгает на него,
-- встаёт и даёт залп искрами веером. Когда здоровья остаётся половина, злится:
-- бегает быстрее и стреляет чаще и шире. Из зала (от дома на «Зал» в обе стороны)
-- не уходит. Разбит — сигнал Broken: провод уровня открывает решётку к мастеру.

params {
    see = number(2.6, "Просыпается, когда герой ближе"),
    room = number(1.4, "Зал от дома в обе стороны"),
    run = seconds(1.6, "Бежит"),
    aim = seconds(0.6, "Целится перед залпом"),
    speed = number(1.9, "Скорость искры"),
}

local function shoot_fan(me, hero, count, spread)
    local dx, dy = hero.x - me.x, hero.y - me.y
    local base = math.atan2(dy, dx)
    for i = 0, count - 1 do
        local a = base + (i - (count - 1) / 2) * spread
        local v = me.params.speed
        scene.shoot(me.x + math.cos(a) * 0.22, me.y + 0.08 + math.sin(a) * 0.1,
            math.cos(a) * v, math.sin(a) * v)
    end
    scene.sound("swing", me.x, me.y, 0.8)
    scene.shake(0.02, 0.15)
end

function update(me, hero, dt)
    me.home_x = me.home_x or me.x
    me.hp_full = me.hp_full or me.hp
    me.move = 0
    me.jump = false
    if not me.alive then
        return
    end
    local dx = hero.x - me.x
    if not me.awake then
        if math.abs(dx) < me.params.see and math.abs(hero.y - me.y) < 0.8 then
            me.awake = true
            me.state, me.left = "run", me.params.run
            scene.sound("metal", me.x, me.y, 1.0)
        end
        return
    end
    -- Половина здоровья: всё быстрее (злится).
    local angry = me.hp * 2 <= me.hp_full
    local pace = if angry then 1.6 else 1.0
    me.face = if dx < 0 then -1 else 1
    me.left = (me.left or 0) - dt * pace
    local lo, hi = me.home_x - me.params.room, me.home_x + me.params.room
    local toward = me.face
    if (toward < 0 and me.x <= lo) or (toward > 0 and me.x >= hi) then
        toward = 0
    end
    if me.state == "run" then
        me.move = toward * (if angry then 1 else 0.7)
        if me.left <= 0 then
            me.state, me.left = "jump", 0.7
            me.jump = true
            scene.sound("jump", me.x, me.y, 0.8)
        end
    elseif me.state == "jump" then
        me.move = toward
        if me.left <= 0 then
            me.state, me.left = "aim", me.params.aim
        end
    elseif me.state == "aim" then
        if me.left <= 0 then
            if angry then
                shoot_fan(me, hero, 5, 0.3)
            else
                shoot_fan(me, hero, 3, 0.35)
            end
            me.state, me.left = "run", me.params.run
        end
    end
end

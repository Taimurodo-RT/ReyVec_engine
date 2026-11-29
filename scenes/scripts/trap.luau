-- Ловушка с задержкой (9.10): герой наступил — через «задержку» секунд выскакивают
-- шипы, держатся «держать» секунд и прячутся. Числа — свойства плитки в файле сцены.

function update(me, hero, dt)
end

function on_touch(me, hero)
    if me.busy then
        return
    end
    me.busy = true
    wait(me.props["задержка"] or 0.5)
    scene.show("шипы ловушки")
    -- Звон, искры и лёгкая тряска (9.10б).
    scene.sound("metal", me.x, me.y, 0.8)
    scene.burst("metal", me.x, me.y, 0.6)
    scene.shake(0.012, 0.15)
    wait(me.props["держать"] or 1.0)
    scene.hide("шипы ловушки")
    me.busy = false
end

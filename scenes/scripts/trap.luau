-- Ловушка с задержкой (9.10): герой наступил — через «Задержку» секунд выскакивают
-- шипы, держатся «Держать» секунд и прячутся. Числа — настройки поведения: в редакторе
-- они в карточке «Поведения» у предмета, в файле сцены — `params` у поведения.

params {
    delay = seconds(0.5, "Задержка"),
    hold = seconds(1.0, "Держать"),
}

function update(me, hero, dt)
end

function on_touch(me, hero)
    if me.busy then
        return
    end
    me.busy = true
    -- Звуки из файлов (Зв.1): путь от папки сцены, WAV или OGG.
    scene.sound("sounds/tick.ogg", me.x, me.y)
    wait(me.params.delay)
    scene.show("шипы ловушки")
    -- Звон, искры и лёгкая тряска (9.10б).
    scene.sound("metal", me.x, me.y, 0.8)
    scene.burst("metal", me.x, me.y, 0.6)
    scene.shake(0.012, 0.15)
    wait(me.params.hold)
    scene.hide("шипы ловушки")
    scene.sound("sounds/clack.wav", me.x, me.y, 0.8)
    me.busy = false
end

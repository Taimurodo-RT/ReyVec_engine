-- Флажок Лесной башни (витрина, Кам.1): сундук открыли — провод шлёт флажку сигнал, и
-- кадр на три секунды показывает камера уровня «флаг» (подлетает за 1,2 с), потом
-- снова камера за плечом героя.

function on_signal(me, name, from)
    scene.camera("флаг", 1.2)
    me.left = 3.0
end

function update(me, hero, dt)
    if me.left and me.left > 0 then
        me.left = me.left - dt
        if me.left <= 0 then
            scene.camera()
        end
    end
end

-- Пульт фары робота (9.13в). «фара» — своё действие игры: оно объявлено в файле
-- сцены (actions: [(name: "фара", keys: ["F"])]), клавишу можно поменять в файле
-- настроек управления, раздел «свои». input.pressed("имя") — нажато с прошлого шага,
-- input.held("имя") — зажато сейчас. Встроенные тоже читаются: input.held("прыжок").

function update(me, hero, dt)
    if input.pressed("фара") then
        me.on = not me.on
        if me.on then
            scene.show("свет фары")
        else
            scene.hide("свет фары")
        end
    end
end

-- Сторож (10.4): синяя кнопка шлёт ему сигнал проводом `do: Signal`. На каждый сигнал
-- он переключает ворота и ленту, а через секунду подбрасывает мячи на ленте.

function on_signal(me, name, from)
    if name ~= "Pressed" then
        return
    end
    scene.toggle("ворота")
    scene.toggle("лента")
    wait(1.0)
    for _, ball in ipairs({ "мяч 1", "мяч 2", "мяч 3" }) do
        scene.push(ball, 0, 4, 0)
    end
end

function update(me, hero, dt) end

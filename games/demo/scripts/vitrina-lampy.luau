-- Лампы Кладовой (витрина, Жн.1): профиль игрока помнит, сколько раз сюда заходили,
-- даже после «Новой игры» и загрузки. Сколько раз — столько ламп горит (до трёх).

function update(me, hero, dt)
    if me.done then
        return
    end
    me.done = true
    local n = profile.add("vitrina.kladovaya")
    for i = 1, math.min(n, 3) do
        scene.show("лампа " .. i)
    end
end

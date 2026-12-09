-- Логика экрана ui/demo.rui (ЛЭ.3): файл подключён строкой script("ui/demo.luau")
-- в head экрана. Правка файла сразу видна в окне.
--
-- Блоку в разметке дают имя: Button("Взять").id(take_item). Скрипт слушает его:
--   ui.on_click("имя", function(row) … end)        — нажали
--   ui.on_drop("имя", function(what, row) … end)   — на блок бросили то, что несли
--   ui.on_open("Inventory", …), ui.on_close(…)     — экран открыт, закрыт
-- Что скрипт может:
--   ui.open("Settings"), ui.back(), ui.close(), ui.quit(), ui.log("текст")
--   ui.next_lang(), ui.next_theme()
--   ui.get("game.hero.hp")  — прочитать данные игры (менять их нельзя)
--   screen.x = 5            — свои данные экрана, разметка читает их как screen.x
--   game.respawn()          — герой в начало уровня с полным здоровьем
--   game.heal(3)            — здоровье 3 (от 1 до наибольшего)
--   game.give("Меч", 1), game.take("Меч", 1) — положить в сумку, забрать из неё
--   game.move(1, 3)         — поменять местами ячейки сумки (номера с 1)
--   game.spend(5)           — потратить монеты героя (не хватает — ничего не тратится)
-- game.respawn и game.heal работают в сцене с героем (N).

ui.on_click("new_game", function()
    ui.log("Новая игра: герой в начале уровня")
    game.respawn()
    ui.close()
end)

-- Сумка (экран Inventory). Предметы держит игра: game.inventory.items.count,
-- game.inventory.items.0.name, .0.count… Скрипт решает, что с ними делать.
local LOOT = { "Меч", "Щит", "Зелье", "Кирка", "Факел", "Ключ", "Хлеб", "Руда", "Свиток", "Лук" }

local function cells()
    return ui.get("game.inventory.items.count") or 0
end

-- Имя и число предмета в ячейке (номер с 0, как в разметке).
local function cell(i)
    local at = "game.inventory.items." .. i
    return ui.get(at .. ".name"), ui.get(at .. ".count") or 0
end

-- «Взять»: следующий предмет по кругу; такой уже есть — одним больше.
ui.on_click("take_item", function()
    local total = 0
    for i = 0, cells() - 1 do
        local _, count = cell(i)
        total += count
    end
    game.give(LOOT[total % #LOOT + 1], 1)
end)

-- «Выбросить»: последняя ячейка целиком.
ui.on_click("drop_item", function()
    local n = cells()
    if n > 0 then
        local name, count = cell(n - 1)
        game.take(name, count)
    end
end)

-- «+100»: сто разных предметов, чтобы было что прокручивать.
ui.on_click("fill_bag", function()
    local from = cells()
    for i = from, from + 99 do
        game.give(LOOT[i % #LOOT + 1] .. " " .. (i + 1), i * 7 % 30 + 1)
    end
end)

-- Ячейку бросили на другую ячейку: меняются местами. what — номер той, что несли
-- (с 0, из .drag(item.index)), row — строка, куда бросили (с 1).
ui.on_drop("cell", function(what, row)
    game.move(what + 1, row)
end)

-- Ячейку бросили на «Выбросить».
ui.on_drop("drop_item", function(what)
    local name, count = cell(what)
    if name then
        game.take(name, count)
    end
end)

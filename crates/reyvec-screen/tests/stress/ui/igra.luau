-- Стресс-тест 3: «Котёл алхимика» (ui/igra.rui). Все места на круге, в сотах и в
-- веере считает скрипт: язык экранов раскладывает строки, столбцы и сетки, а круг и
-- дуга — это геометрия, её проще посчитать здесь и отдать готовые x, y, угол.

local ING = {
    { icon = "leaf", color = "#7FD36B", name = "Мята" },
    { icon = "flower-2", color = "#E06C9F", name = "Чертополох" },
    { icon = "gem", color = "#7FD3FF", name = "Лунный камень" },
    { icon = "flame", color = "#F5A54A", name = "Саламандра" },
    { icon = "droplet", color = "#4AA8FF", name = "Роса" },
    { icon = "bone", color = "#E8DCC0", name = "Кость" },
    { icon = "sparkles", color = "#E8C46A", name = "Пыльца фей" },
    { icon = "skull", color = "#B79CFF", name = "Тень" },
}
local RECIPES = {
    ["Мята+Роса"] = "Зелье бодрости",
    ["Саламандра+Кость"] = "Огненный эликсир",
    ["Лунный камень+Пыльца фей"] = "Сон наяву",
    ["Тень+Чертополох"] = "Яд из теней",
}

local counts = { 5, 3, 2, 4, 6, 1, 2, 0 }
local mix = {}
local ready = 0
local combo = 1
local floats = {}
local runes_on = {}

local function show_slots()
    local slots = {}
    for i, g in ipairs(ING) do
        local a = (i - 1) / #ING * math.pi * 2 - math.pi / 2
        slots[i] = { icon = g.icon, color = g.color, n = counts[i], name = g.name,
            x = math.floor(math.cos(a) * 300), y = math.floor(math.sin(a) * 300) }
    end
    screen.slots = slots
end

local function show_ring()
    local ring = {}
    local n = 36
    for i = 1, n do
        local a = (i - 1) / n * math.pi * 2 - math.pi / 2
        ring[i] = { x = math.floor(math.cos(a) * 170), y = math.floor(math.sin(a) * 170), on = (i - 1) / n < ready }
    end
    screen.ring = ring
end

local function show_pot()
    local names = {}
    for _, i in ipairs(mix) do table.insert(names, ING[i].name) end
    screen.mix = #names > 0 and table.concat(names, " + ") or "Пусто. Брось что-нибудь"
    local key = table.concat(names, "+")
    screen.potion = RECIPES[key] or (#names >= 2 and "Мутная жижа" or "Котёл")
    screen.heat = 60 + #mix * 25
    screen.mixing = #mix > 0
    -- Свечение котла — цветом последнего брошенного ингредиента (Вт.14: цвет из данных).
    screen.brew_glow = #mix > 0 and (ING[mix[#mix]].color .. "A0") or "#7FF0B030"
end

local function show_cards()
    local CARDS = {
        { name = "Искра", text = "Подогреть котёл на 30°", cost = 1, icon = "flame", art = "#5A2A10" },
        { name = "Ледяной вздох", text = "Остудить, спасти зелье от выкипания", cost = 2, icon = "snowflake", art = "#123A5A" },
        { name = "Помешать", text = "Комбо +1, готовность +10 %", cost = 0, icon = "refresh-cw", art = "#2D5A44" },
        { name = "Двойная порция", text = "Следующий ингредиент считается дважды", cost = 3, icon = "copy", art = "#4A2D5A" },
        { name = "Шёпот рун", text = "Включить случайную руну", cost = 2, icon = "wand-sparkles", art = "#1E3A50" },
        { name = "Очистка", text = "Вылить котёл, вернуть половину", cost = 1, icon = "trash", art = "#3A3A3A" },
        { name = "Удача", text = "Шанс на редкое зелье ×2", cost = 4, icon = "clover", art = "#3A5A20" },
    }
    local n = #CARDS
    local out = {}
    for i, c in ipairs(CARDS) do
        local t = (i - (n + 1) / 2) -- -3..3
        out[i] = { id = i, name = c.name, text = c.text, cost = c.cost, icon = c.icon, art = c.art,
            x = math.floor(t * 120), y = math.floor(math.abs(t) * math.abs(t) * 6), angle = t * 7,
            -- Средняя карта сверху, к краям — ниже (Вт.13: .z).
            z = -math.abs(t) }
    end
    screen.cards = out
end

local function show_hexes()
    local icons = { "shield", "zap", "heart", "eye", "wind", "moon", "sun", "star", "anchor", "feather", "hourglass", "key" }
    local out = {}
    local k = 0
    for row = 0, 3 do
        for col = 0, 2 do
            k = k + 1
            local x = col * 92 + (row % 2) * 46 + 20
            local y = row * 80 + 10
            out[k] = { x = x, y = y, icon = icons[k], on = runes_on[k] == true }
        end
    end
    screen.hexes = out
    local n = 0
    for _, v in pairs(runes_on) do if v then n = n + 1 end end
    screen.rune_text = "Включено рун: " .. tostring(n) .. " из 12. Каждая руна усиливает зелье."
end

local function show_floats()
    screen.floats = floats
end

local function show_all()
    show_slots()
    show_ring()
    show_pot()
    show_hexes()
    show_floats()
    screen.combo = combo
end

ui.on_open("Kotel", function()
    screen.level = 7
    screen.hp = 0.72
    screen.hp_text = "720 / 1000"
    screen.mana = 0.45
    screen.tab = "kotel"
    screen.facing = 35
    screen.place = "Подвал гильдии"
    screen.say = "Мята и роса дают бодрость. Попробуй, только не перегрей!"
    screen.buffs = {
        { icon = "shield", color = "#7FD3FF", left = 0.8 },
        { icon = "zap", color = "#E8C46A", left = 0.35 },
        { icon = "skull", color = "#B79CFF", left = 0.6 },
    }
    local dots = { { 0, 0, 14, "#E8C46A" } }
    for i = 1, 9 do
        local a = i * 2.1
        local r = 30 + (i * 37) % 70
        table.insert(dots, { math.floor(math.cos(a) * r), math.floor(math.sin(a) * r), 8,
            (i % 3 == 0) and "#FF6B6B" or "#7FD36B" })
    end
    local md = {}
    for i, d in ipairs(dots) do md[i] = { x = d[1], y = d[2], s = d[3], color = d[4] } end
    screen.map_dots = md
    show_cards()
    show_all()
end)

local function throw(i)
    if counts[i] == nil or counts[i] <= 0 then
        screen.say = "Кончилось: " .. (ING[i] and ING[i].name or "?") .. "."
        return
    end
    counts[i] = counts[i] - 1
    table.insert(mix, i)
    if #mix > 2 then table.remove(mix, 1) end
    ready = math.min(1, ready + 0.2)
    combo = combo + 1
    floats = { { text = "+" .. ING[i].name, size = 28, color = ING[i].color, x = 0, y = -230 } }
    screen.say = ""
    show_all()
end

ui.on_click("slot", function(row) throw(row) end)
for k = 1, 8 do
    ui.on_key(tostring(k), function() throw(k) end)
end

local function brew()
    if ready < 0.4 then
        screen.say = "Рано: зелье ещё не готово."
        return
    end
    local name = screen.potion
    floats = { { text = name .. "!", size = 44, color = "#7FF0B0", x = 0, y = -250 },
        { text = "+" .. tostring(combo * 10) .. " опыта", size = 26, color = "#E8C46A", x = 120, y = -190 } }
    mix = {}
    ready = 0
    combo = 1
    show_all()
end
ui.on_click("brew", brew)
ui.on_key("space", brew)

ui.on_click("rune", function(row)
    runes_on[row] = not runes_on[row]
    show_hexes()
end)

ui.on_click("card", function(row)
    local c = screen.cards[row]
    if c == nil then return end
    if c.name == "Помешать" then
        combo = combo + 1
        ready = math.min(1, ready + 0.1)
    elseif c.name == "Искра" then
        screen.heat = (screen.heat or 60) + 30
    end
    floats = { { text = c.name, size = 30, color = "#B79CFF", x = 0, y = -230 } }
    show_all()
end)

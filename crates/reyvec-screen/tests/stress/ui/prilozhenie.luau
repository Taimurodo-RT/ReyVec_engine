-- Стресс-тест 2: «Мастерская заказов» (ui/prilozhenie.rui).
-- Все заказы живут в таблице скрипта `all`; на экран идёт отфильтрованная и
-- отсортированная копия (screen.orders), а для доски — screen.cards.

local CLIENTS = { "Анна Смирнова", "ООО «Ворота»", "Пётр Ильин", "Кафе «Огонёк»", "Мария Лис",
    "Дача Соколовых", "Тимур Ахмедов", "Школа №12", "Олег Бык", "Театр кукол", "Вера Нос", "Гостиница «Юг»" }
local ITEMS = { "Кованые ворота с виноградом", "Каминная решётка", "Подсвечник на 5 свечей",
    "Перила для лестницы, 4 м", "Мангал с крышей", "Вывеска «Кафе»", "Флюгер-петух",
    "Козырёк над крыльцом", "Набор кочерга и совок", "Кровать с узором", "Лавка в сад", "Ножи кухонные, 3 шт" }
local COLORS = { "#F5A54A", "#7FB2FF", "#7FD36B", "#E06C9F", "#B79CFF", "#5ED1C6" }
local ST = {
    new = "Новый", work = "В работе", done = "Готов", late = "Просрочен",
}
local ST_KEYS = { "new", "work", "work", "done", "late", "new", "work", "done" }

local all = {}
local sort_key, sort_down = "num", false
local SORT_NAMES = { num = "по номеру", client = "по клиенту", due = "по сроку", sum = "по сумме" }

local function make_orders()
    all = {}
    for i = 1, 60 do
        local st = ST_KEYS[(i * 7) % #ST_KEYS + 1]
        local day = (i * 5) % 28 + 1
        table.insert(all, {
            num = 1000 + i,
            client = CLIENTS[(i * 5) % #CLIENTS + 1],
            item = ITEMS[(i * 3) % #ITEMS + 1],
            st = st,
            due_n = day,
            sum = ((i * 3731) % 90 + 5) * 500,
            color = COLORS[i % #COLORS + 1],
            ready = (st == "done") and 1 or ((i * 13) % 10) / 10,
            note = "",
            urgent = false,
        })
    end
end

local function due_text(o)
    return tostring(o.due_n) .. " янв"
end

local function find(num)
    for _, o in ipairs(all) do
        if o.num == num then return o end
    end
    return nil
end

local function show_table()
    local q = string.lower(screen.search or "")
    local f = screen.filter or "all"
    local rows = {}
    for _, o in ipairs(all) do
        local ok = (f == "all") or (o.st == f)
        if ok and q ~= "" then
            ok = string.find(string.lower(o.client .. " " .. o.item .. " " .. o.num), q, 1, true) ~= nil
        end
        if ok then table.insert(rows, o) end
    end
    table.sort(rows, function(a, b)
        local x, y = a[sort_key], b[sort_key]
        if sort_key == "due" then x, y = a.due_n, b.due_n end
        if x == y then return a.num < b.num end
        if sort_down then return x > y end
        return x < y
    end)
    local out = {}
    for i, o in ipairs(rows) do
        out[i] = { num = o.num, client = o.client, item = o.item, st = o.st, status = ST[o.st],
            due = due_text(o), sum = o.sum, color = o.color }
    end
    screen.orders = out
    screen.shown_count = #out
    screen.total = #all
    screen.sort_name = SORT_NAMES[sort_key] .. (sort_down and " ↓" or " ↑")
    -- Счётчики на чипах.
    local n = { all = #all, new = 0, work = 0, done = 0, late = 0 }
    for _, o in ipairs(all) do n[o.st] = n[o.st] + 1 end
    screen.filters = {
        { key = "all", name = "Все", n = n.all, color = "#8A93A6" },
        { key = "new", name = "Новые", n = n.new, color = "#7FB2FF" },
        { key = "work", name = "В работе", n = n.work, color = "#F5A54A" },
        { key = "late", name = "Просрочены", n = n.late, color = "#FF6B6B" },
        { key = "done", name = "Готовы", n = n.done, color = "#7FD36B" },
    }
    screen.sections = {
        { key = "orders", icon = "clipboard-list", name = "Заказы", count = n.new + n.work + n.late },
        { key = "clients", icon = "users", name = "Клиенты", count = #CLIENTS },
        { key = "stock", icon = "package", name = "Склад", count = 3 },
        { key = "money", icon = "wallet", name = "Деньги", count = 0 },
        { key = "calendar", icon = "calendar", name = "Календарь", count = n.late },
        { key = "help", icon = "circle-question-mark", name = "Помощь", count = 0 },
    }
end

local function show_board()
    local cards = {}
    local counts = { new = 0, work = 0, late = 0, done = 0 }
    for _, o in ipairs(all) do
        if #cards < 24 then
            table.insert(cards, { num = o.num, item = o.item, client = o.client, due = due_text(o),
                color = o.color, ready = o.ready, col = o.st })
            counts[o.st] = counts[o.st] + 1
        end
    end
    screen.cards = cards
    screen.columns = {
        { key = "new", name = "Новые", color = "#7FB2FF", n = counts.new },
        { key = "work", name = "В работе", color = "#F5A54A", n = counts.work },
        { key = "late", name = "Просрочены", color = "#FF6B6B", n = counts.late },
        { key = "done", name = "Готовы", color = "#7FD36B", n = counts.done },
    }
end

local function show_card()
    local o = find(screen.sel or 0)
    if o == nil then
        screen.sel = 0
        screen.sel_text = "ничего"
        return
    end
    screen.d_num = o.num
    screen.d_item = o.item
    screen.d_client = o.client
    screen.d_phone = "+7 900 " .. tostring(100 + o.num % 900) .. "-" .. tostring(10 + o.num % 90)
    screen.d_color = o.color
    screen.d_ready = o.ready
    screen.d_ready_text = tostring(math.floor(o.ready * 100 + 0.5)) .. " %"
    screen.d_note = o.note
    screen.d_urgent = o.urgent
    screen.d_log = {
        { text = "Заказ принят", when = "3 янв, 10:20", last = false },
        { text = "Эскиз согласован с клиентом", when = "4 янв, 16:05", last = false },
        { text = "Металл закуплен", when = "6 янв, 09:40", last = false },
        { text = "Статус: " .. ST[o.st], when = "сегодня", last = true },
    }
    screen.sel_text = "заказ #" .. tostring(o.num)
end

ui.on_open("Main", function()
    make_orders()
    screen.section = "orders"
    screen.tab = "table"
    screen.filter = "all"
    screen.search = ""
    screen.sel = 0
    screen.sel_text = "ничего"
    screen.confirm = false
    -- Скрытая карточка всё равно читает свои данные: пустые значения заранее.
    screen.d_num = 0
    screen.d_item = ""
    screen.d_client = ""
    screen.d_phone = ""
    screen.d_color = "#000000"
    screen.d_ready = 0
    screen.d_ready_text = ""
    screen.d_note = ""
    screen.d_urgent = false
    screen.d_log = {}
    screen.disk = 0.62
    screen.disk_text = "6,2 из 10 ГБ: фото эскизов"
    screen.status = "60 заказов · обновлено только что"
    screen.kpi = {
        { name = "Выручка за месяц", value = "412 000 ₽", delta = "+18 % к декабрю", down = false },
        { name = "Заказов в работе", value = "17", delta = "+4 за неделю", down = false },
        { name = "Просрочено", value = "5", delta = "+2 за неделю", down = true },
        { name = "Средний чек", value = "24 200 ₽", delta = "−3 %", down = true },
    }
    local m = { { "июл", 210 }, { "авг", 260 }, { "сен", 180 }, { "окт", 320 }, { "ноя", 290 }, { "дек", 350 }, { "янв", 412 } }
    local months = {}
    for i, x in ipairs(m) do months[i] = { name = x[1], v = x[2], h = x[2] * 0.6 } end
    screen.months = months
    screen.f_name = "Кузница Петрова"
    screen.f_phone = "+7 900 123-45-67"
    screen.f_addr = "Тула, ул. Оружейная, 7"
    screen.f_cur = "rub"
    screen.f_days = 3
    screen.f_saved = ""
    screen.notify = {
        { key = "new", on = true, name = "Новый заказ", about = "Письмо и звук, когда клиент оставил заявку на сайте." },
        { key = "late", on = true, name = "Просрочка", about = "Каждое утро список заказов, у которых вышел срок." },
        { key = "pay", on = false, name = "Оплата", about = "Когда клиент оплатил заказ по ссылке." },
    }
    show_table()
    show_board()
end)

-- Живой поиск (Вт.15): поле шлёт change на каждую букву.
ui.on_change("search", function(value)
    screen.search = value
    show_table()
end)

ui.on_submit("search", function(value)
    screen.search = value
    show_table()
end)

-- Фильтры, вкладки и выбор строки ставят screen.* сами (.choose): скрипт слушает
-- изменения по имени блока там, где нужно пересчитать.
-- .choose сам пишет screen.sel; обработчик получает (значение, строка).
ui.on_change("row", function(num, row)
    screen.sel = num
    show_card()
end)

local function sort_by(key)
    if sort_key == key then sort_down = not sort_down else sort_key, sort_down = key, false end
    show_table()
end
ui.on_click("sort_num", function() sort_by("num") end)
ui.on_click("sort_client", function() sort_by("client") end)
ui.on_click("sort_due", function() sort_by("due") end)
ui.on_click("sort_sum", function() sort_by("sum") end)

ui.on_click("close_card", function() screen.sel = 0 screen.sel_text = "ничего" end)

ui.on_change("ready", function(value)
    local o = find(screen.d_num)
    if o then
        o.ready = value
        screen.d_ready_text = tostring(math.floor(value * 100 + 0.5)) .. " %"
        if value >= 1 then o.st = "done" end
        show_table()
        show_board()
    end
end)
ui.on_submit("note", function(value) local o = find(screen.d_num) if o then o.note = value end end)
ui.on_change("urgent", function(value) local o = find(screen.d_num) if o then o.urgent = value end end)

ui.on_click("mark_done", function()
    local o = find(screen.d_num)
    if o then
        o.st = "done"
        o.ready = 1
        show_table()
        show_board()
        show_card()
        screen.status = "Заказ #" .. tostring(o.num) .. " готов"
    end
end)

ui.on_click("ask_delete", function() screen.confirm = true end)
ui.on_click("cancel_delete", function() screen.confirm = false end)
ui.on_click("do_delete", function()
    for i, o in ipairs(all) do
        if o.num == screen.d_num then table.remove(all, i) break end
    end
    screen.status = "Заказ #" .. tostring(screen.d_num) .. " удалён"
    screen.confirm = false
    screen.sel = 0
    screen.sel_text = "ничего"
    show_table()
    show_board()
end)

ui.on_click("new_order", function()
    local num = 1000 + #all + 1
    table.insert(all, 1, { num = num, client = "Новый клиент", item = "Опишите изделие", st = "new",
        due_n = 28, sum = 0, color = "#8A93A6", ready = 0, note = "", urgent = false })
    screen.sel = num
    show_table()
    show_board()
    show_card()
end)

-- Доска: карточку бросили в колонку `row`, `what` — номер заказа.
ui.on_drop("column", function(what, row)
    local col = screen.columns[row]
    local o = find(what)
    if col and o then
        o.st = col.key
        show_board()
        show_table()
        screen.status = "Заказ #" .. tostring(o.num) .. " → " .. col.name
    end
end)

ui.on_click("save_settings", function() screen.f_saved = "Сохранено в 12:41" end)
ui.on_click("reset_settings", function() screen.f_days = 3 screen.f_saved = "" end)

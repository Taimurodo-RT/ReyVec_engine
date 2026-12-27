-- Стресс-тест 1: данные и поведение сайта «Горн» (ui/sait.rui).

local function fill_home()
    screen.avatars = {
        { color = "#F5A54A" }, { color = "#7FB2FF" }, { color = "#7FD36B" },
        { color = "#E06C9F" }, { color = "#B79CFF" },
    }
    screen.builds = {
        { icon = "circle-check", color = "#7FD36B", name = "Лесная башня · Windows", when = "2 минуты назад", done = 1 },
        { icon = "loader", color = "#F5A54A", name = "Лесная башня · Steam Deck", when = "идёт, 64 %", done = 0.64 },
        { icon = "circle-check", color = "#7FD36B", name = "Кузня · демо", when = "сегодня, 09:12", done = 1 },
        { icon = "circle-x", color = "#FF6B6B", name = "Кузня · Linux", when = "упала проверка звука", done = 0.3 },
        { icon = "clock", color = "#8A93A6", name = "Подземные ходы · ночная", when = "в очереди", done = 0 },
    }
    screen.logos = {
        { icon = "trees", name = "Лесная студия" }, { icon = "anvil", name = "Наковальня" },
        { icon = "ghost", name = "Призрак" }, { icon = "rocket", name = "Орбита" },
        { icon = "fish", name = "Карась Games" },
    }
    screen.features = {
        { icon = "hammer", title = "Сборка по коммиту", text = "Каждый пуш — готовые архивы под Windows, Linux и Steam Deck через пять минут." },
        { icon = "shield-check", title = "Проверки до игроков", text = "Бот проходит уровни, сверяет кадры и ловит падения раньше отзывов в Steam." },
        { icon = "upload", title = "Выкладка в один щелчок", text = "Steam, itch.io и свой сайт. Ключи хранятся у нас, а не в чате студии." },
        { icon = "chart-line", title = "Кадры и память", text = "Время кадра на десяти видеокартах и график памяти по каждой сборке." },
        { icon = "languages", title = "Переводы без таблиц", text = "Переводчики правят строки прямо в сборке, видят, где текст вылез за край." },
        { icon = "users", title = "Для всей студии", text = "Художникам — сборка по ссылке, программистам — журнал, продюсеру — сроки." },
    }
    screen.steps = {
        { n = 1, title = "Подключите репозиторий", text = "GitHub, GitLab или свой сервер. Горн сам найдёт проект.", last = false },
        { n = 2, title = "Выберите площадки", text = "Отметьте, куда выкладывать, и кто в студии может нажать «Выпустить».", last = false },
        { n = 3, title = "Пеките", text = "Сохраняйте работу как обычно. Остальное — забота печи.", last = true },
    }
    screen.faq = {
        { q = "Нужен ли свой сервер?", a = "Нет. Сборки идут на наших машинах с видеокартами, вы платите только за минуты.", open = false },
        { q = "Какие движки поддерживаются?", a = "Любые, что собираются из командной строки: Godot, Unity, Unreal, свои движки.", open = false },
        { q = "Можно ли перейти с другого сервиса?", a = "Да, перенос настроек занимает около часа, поможем бесплатно.", open = false },
        { q = "Что будет, если я перестану платить?", a = "Сборки останутся доступны для скачивания ещё 90 дней.", open = false },
    }
    screen.quotes_left = {
        { text = "Раньше релиз был праздником на всю ночь. Теперь это кнопка после обеда.", who = "Марк Ли", studio = "Лесная студия", color = "#7FD36B" },
        { text = "Бот нашёл дыру в полу, через которую игроки падали из уровня. За день до релиза.", who = "Ира Сомова", studio = "Наковальня", color = "#F5A54A" },
    }
    screen.quotes_right = {
        { text = "Переводчики наконец видят, где их текст не влез.", who = "Томас Берг", studio = "Орбита", color = "#7FB2FF" },
        { text = "Мы вчетвером, без своего админа. Горн и есть наш админ: сборки, ключи, выкладка, всё в одном месте.", who = "Аня Ким", studio = "Карась Games", color = "#E06C9F" },
    }
    -- Вложенный список скрипт записать не может: у подвала три отдельных списка.
    -- Подвал: колонки со своими ссылками — список в списке (Вт.14).
    screen.footer = {
        { title = "Продукт", links = { { text = "Возможности" }, { text = "Цены" }, { text = "Что нового" }, { text = "Дорожная карта" } } },
        { title = "Студиям", links = { { text = "Истории" }, { text = "Перенос" }, { text = "Скидки инди" } } },
        { title = "Помощь", links = { { text = "Документация" }, { text = "Статус печей" }, { text = "Связаться" }, { text = "Сообщество" } } },
    }
    screen.email = ""
    screen.email_note = "Отписаться можно в любом письме."
    screen.email_bad = false
    screen.login = false
    screen.login_mail = ""
    screen.login_pass = ""
    screen.login_note = ""
    screen.remember = true
end

local function fill_plans()
    local year = screen.yearly == true
    local function price(m)
        if year then
            return tostring(math.floor(m * 0.8)) .. " €"
        end
        return tostring(m) .. " €"
    end
    screen.plans = {
        { name = "Искра", price = "0 €", per = "навсегда", best = false, cta = "Начать",
          lines = "{icon=check} 1 проект\n{icon=check} 100 минут сборки\n{icon=check} Windows и Linux" },
        { name = "Пламя", price = price(29), per = "в месяц", best = true, cta = "Взять Пламя",
          lines = "{icon=check} 10 проектов\n{icon=check} 3 000 минут\n{icon=check} Бот-проверки уровней\n{icon=check} Steam и itch.io" },
        { name = "Домна", price = price(99), per = "в месяц", best = false, cta = "Написать нам",
          lines = "{icon=check} Без ограничений\n{icon=check} Свои видеокарты\n{icon=check} Помощь за час" },
    }
end

ui.on_open("Home", function()
    fill_home()
    screen.yearly = false
    fill_plans()
end)

ui.on_change("yearly", function(value)
    screen.yearly = value
    fill_plans()
end)

ui.on_click("faq", function(row)
    -- Открыт один вопрос: щелчок по открытому закрывает его. Поле строки меняется на
    -- месте (Вт.14), список целиком не пересобирается.
    for i, q in ipairs(screen.faq) do
        q.open = (i == row) and not q.open
    end
end)

ui.on_click("subscribe", function()
    local mail = screen.email or ""
    if string.find(mail, "^[^@%s]+@[^@%s]+%.[^@%s]+$") then
        screen.email_bad = false
        screen.email_note = "Готово! Первое письмо придёт " .. mail .. " в начале месяца."
        screen.email = ""
    else
        screen.email_bad = true
        screen.email_note = "Похоже, в адресе ошибка: нужен вид имя@почта.ру"
    end
end)

ui.on_click("sign_in", function() screen.login = true end)
ui.on_click("close_login", function() screen.login = false end)
ui.on_click("close_login_x", function() screen.login = false end)
ui.on_click("do_login", function()
    if (screen.login_mail or "") == "" then
        screen.login_note = "Введите почту."
    else
        screen.login_note = "Это витрина: входа нет, но кнопка работает."
    end
end)
ui.on_click("try_free", function() screen.login = true end)
ui.on_click("choose_plan", function(row) screen.login = true end)
ui.on_click("feature", function(row) end)
ui.on_click("footer_link", function(row) end)
ui.on_click("nav_blog", function() ui.open("Blog") end)

ui.on_open("Blog", function()
    screen.toc = {
        { n = 1, title = "Зачем 40 сборок" }, { n = 2, title = "Очередь печей" },
        { n = 3, title = "Где мы споткнулись" }, { n = 4, title = "Что дальше" },
    }
    screen.toc_here = 1
    screen.article = {
        { kind = "p", text = "В ночь на третье декабря к нам пришли сразу сорок студий: у всех был один и тот же конкурс игр, у всех дедлайн в девять утра. Это история о том, как печь не погасла." },
        { kind = "h", text = "Зачем 40 сборок" },
        { kind = "p", text = "Каждая студия собирает игру под три системы, и каждую сборку проходит бот. Это 120 сборок и 120 прохождений за ночь, на машинах, рассчитанных на тридцать. {b}Очередь{/b} должна была вырасти до шести часов." },
        { kind = "q", text = "Мы решили не покупать машины, а перестать собирать то, что не изменилось." },
        { kind = "h", text = "Очередь печей" },
        { kind = "p", text = "Сборка делится на шаги, у каждого шага есть отпечаток входа. Если отпечаток тот же, шаг берётся из кэша. Звучит просто, но в играх половина входов — огромные картинки и звуки, и считать их отпечаток дольше, чем собрать код." },
        { kind = "code", text = "шаг \"текстуры\" {\n    вход = папка(\"assets/pictures\")\n    отпечаток = по_времени_и_размеру\n}" },
        { kind = "h", text = "Где мы споткнулись" },
        { kind = "p", text = "В четыре утра у трёх студий упала проверка звука: у всех трёх в имени файла был пробел в конце. Это был наш баг, а не их, и мы починили его за двадцать минут, пока студии спали." },
        { kind = "h", text = "Что дальше" },
        { kind = "p", text = "Кэш шагов теперь включён у всех. Средняя сборка стала короче на 41 %, а ночная очередь — на четыре часа." },
    }
end)

ui.on_click("toc", function(row) screen.toc_here = row end)

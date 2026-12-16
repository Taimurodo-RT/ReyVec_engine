-- Калькулятор (витрина UI). Кнопки — из списка screen.keys, табло — screen.shown.
local keys = {
    "C", "±", "%", "÷",
    "7", "8", "9", "×",
    "4", "5", "6", "−",
    "1", "2", "3", "+",
    "0", ".", "⌫", "=",
}

local a = nil      -- первое число
local op = nil     -- действие: + − × ÷
local cur = "0"    -- что на табло
local fresh = true -- следующая цифра начинает новое число

local function show()
    screen.shown = cur
end

local function calc(x, o, y)
    if o == "+" then return x + y end
    if o == "−" then return x - y end
    if o == "×" then return x * y end
    if o == "÷" then
        if y == 0 then return nil end
        return x / y
    end
    return y
end

local function text(n)
    if n == nil then return "Ошибка" end
    if n == math.floor(n) and math.abs(n) < 1e15 then
        return string.format("%d", n)
    end
    return string.format("%.10g", n)
end

local function number()
    return tonumber(cur) or 0
end

ui.on_open("Main", function()
    local list = {}
    for i, k in ipairs(keys) do
        list[i] = { label = k }
    end
    screen.keys = list
    show()
end)

-- Нажатие кнопки с подписью k: мышью или клавишей.
local function press(k)
    if cur == "Ошибка" then
        cur = "0"
    end
    if k:match("^%d$") then
        if fresh or cur == "0" then cur = k else cur = cur .. k end
        fresh = false
    elseif k == "." then
        if fresh then
            cur = "0."
        elseif not cur:find(".", 1, true) then
            cur = cur .. "."
        end
        fresh = false
    elseif k == "C" then
        a, op, cur, fresh = nil, nil, "0", true
    elseif k == "⌫" then
        cur = #cur > 1 and cur:sub(1, -2) or "0"
    elseif k == "±" then
        cur = text(-number())
    elseif k == "%" then
        cur = text(number() / 100)
    elseif k == "=" then
        if op then
            cur = text(calc(a, op, number()))
            a, op = nil, nil
        end
        fresh = true
    else
        if op and not fresh then
            cur = text(calc(a, op, number()))
        end
        a, op, fresh = tonumber(cur), k, true
    end
    show()
end

ui.on_click("key", function(row)
    press(keys[row])
end)

-- Клавиатура: цифры, точка, + − (и на цифровой части), X — умножить, / — делить,
-- Enter или = — посчитать, Backspace — стереть цифру, Delete — сброс.
-- Свой ui.on_key забирает клавишу: Enter не нажмёт кнопку, над которой стоит мышь.
local by_key = {
    period = ".", plus = "+", minus = "−", x = "×", slash = "÷",
    enter = "=", equals = "=", backspace = "⌫", delete = "C",
}
for name, k in pairs(by_key) do
    ui.on_key(name, function()
        press(k)
    end)
end
for d = 0, 9 do
    local k = tostring(d)
    ui.on_key(k, function()
        press(k)
    end)
end

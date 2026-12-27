# Собирает игру в архив для другого ПК (Дм.7): программа, полка движка и папка игры.
# На другом ПК архив распаковывают в любую папку и запускают программу двойным щелчком:
# рядом с собой она находит папку game и сразу открывает игру (главное меню).
#
# Запуск: tools\sobrat-igru.bat (демо «Лес и мастерская» из games\demo).
# Параметры:
#   -Game <папка>     папка проекта игры (с project.ron), по умолчанию games\demo. Можно
#                     полный путь: проект-приложение витрины лежит где угодно.
#   -ExeName <имя>    имя программы и архива латиницей, по умолчанию les-i-masterskaya.
#   -NoBuild          не собирать заново, взять dist\reyvec-igra.exe (проверка в CI).
#
# Программа игрока (reyvec-igra, Дм.8а): без окна консоли, панели счётчиков и служебных
# клавиш песочницы. Она собирается отдельно от update.bat (папка target\igra) и без внешних
# библиотек Visual C++: на чистом Windows их может не быть. Первый раз — несколько минут.

param(
    [string]$Game = "games\demo",
    [string]$ExeName = "les-i-masterskaya",
    [switch]$NoBuild
)

$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

function Write-Step([string]$Text) { Write-Host "`n==> $Text" -ForegroundColor Cyan }
function Write-Ok([string]$Text) { Write-Host "    $Text" -ForegroundColor Green }
function Stop-WithError([string]$Text) {
    Write-Host "`nОШИБКА: $Text" -ForegroundColor Red
    exit 1
}

$gameDir = if ([System.IO.Path]::IsPathRooted($Game)) { $Game } else { Join-Path $Root $Game }
if (-not (Test-Path (Join-Path $gameDir "project.ron"))) {
    Stop-WithError "в папке $Game нет project.ron: это не проект игры."
}
if ($ExeName -notmatch '^[A-Za-z0-9_-]+$') {
    Stop-WithError "имя программы только латиницей, цифрами, - и _ (сейчас «$ExeName»)."
}

if ($NoBuild) {
    $built = Join-Path $Root "dist\reyvec-igra.exe"
    if (-not (Test-Path $built)) { Stop-WithError "нет dist\reyvec-igra.exe: сначала update.bat." }
} else {
    Write-Step "Собираю программу игры (первый раз это может занять несколько минут)"
    $savedFlags = $env:RUSTFLAGS
    $env:RUSTFLAGS = "-C target-feature=+crt-static"
    $saved = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    try {
        & cargo build --profile igra -p reyvec-sandbox --bin reyvec-igra --target-dir (Join-Path $Root "target\igra")
        $code = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $saved
        $env:RUSTFLAGS = $savedFlags
    }
    if ($code -ne 0) { Stop-WithError "сборка не удалась (код $code). Пришли этот текст разработчику." }
    $built = Join-Path $Root "target\igra\igra\reyvec-igra.exe"
}

Write-Step "Складываю папку игры"
$outRoot = Join-Path $Root "dist\igra"
$folder = Join-Path $outRoot $ExeName
if (Test-Path $folder) { Remove-Item -Recurse -Force $folder }
New-Item -ItemType Directory -Force -Path $folder | Out-Null
Copy-Item -Force $built (Join-Path $folder "$ExeName.exe")
Copy-Item -Recurse -Force (Join-Path $Root "engine-content") (Join-Path $folder "engine-content")
Copy-Item -Recurse -Force $gameDir (Join-Path $folder "game")
# Сохранения и настройки разработчика в архив не идут.
foreach ($own in @("settings", "saves")) {
    $p = Join-Path $folder "game\$own"
    if (Test-Path $p) { Remove-Item -Recurse -Force $p }
}
$commit = (git rev-parse --short=9 HEAD).Trim()
$stamp = Get-Date -Format "yyyy-MM-dd HH:mm"
$readme = @(
    "Как запустить",
    "",
    "1. Распакуй архив в любую папку (не запускай прямо из архива).",
    "2. Дважды щёлкни $ExeName.exe.",
    "",
    "Нужна видеокарта с Vulkan (любая не старше 2016 года) и свежий драйвер.",
    "Настройки и сохранения лежат рядом с программой, в папке settings.",
    "Если игра не открылась, пришли файл reyvec.log из этой папки.",
    "",
    "Сборка: коммит $commit, $stamp"
)
[System.IO.File]::WriteAllLines((Join-Path $folder "README.txt"), $readme, (New-Object System.Text.UTF8Encoding($true)))

# Авторы и лицензии (титры): полка движка (шрифты, значки; у игровых значков
# game-icons.net лицензия CC BY 3.0 требует назвать авторов), потом файл проекта
# credits.txt, если он есть (его дописывает редактор при импорте шрифтов и прочего).
Write-Step "Пишу авторов и лицензии (CREDITS.txt)"
$credits = New-Object System.Collections.Generic.List[string]
foreach ($part in @("engine-content\CREDITS.txt", "engine-content\icons\game-icons\CREDITS.txt")) {
    $p = Join-Path $Root $part
    if (-not (Test-Path $p)) { Stop-WithError "нет ${part}: без него нельзя назвать авторов." }
    $credits.AddRange([System.IO.File]::ReadAllLines($p, [System.Text.Encoding]::UTF8))
    $credits.Add("")
}
$own = Join-Path $gameDir "credits.txt"
if (Test-Path $own) {
    $credits.Add("Проект игры")
    $credits.Add("")
    $credits.AddRange([System.IO.File]::ReadAllLines($own, [System.Text.Encoding]::UTF8))
}
[System.IO.File]::WriteAllLines((Join-Path $folder "CREDITS.txt"), $credits, (New-Object System.Text.UTF8Encoding($true)))
Write-Ok "CREDITS.txt: $($credits.Count) строк"

Write-Step "Упаковываю в архив"
$zip = Join-Path $outRoot "$ExeName.zip"
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path $folder -DestinationPath $zip
$mb = [math]::Round((Get-Item $zip).Length / 1MB, 1)
Write-Ok "Готово: dist\igra\$ExeName.zip ($mb МБ)"
Write-Host "`nСкопируй архив на другой ПК, распакуй и запусти $ExeName.exe." -ForegroundColor Green
exit 0

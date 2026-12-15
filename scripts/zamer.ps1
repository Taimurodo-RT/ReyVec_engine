# Замер скорости 2D (Дм.0, задача 10.1): по очереди открывает три сцены на выбранной
# видеокарте, каждую на несколько секунд, и дописывает итог в файл dist\zamer-*.txt.
# Запуск: tools\zamer.bat (встроенная Radeon), tools\zamer.bat -Gpu 5080, tools\zamer.bat -Seconds 30.
# tools\zamer.bat -Demo (Дм.8и): вместо трёх сцен — четыре уровня демо-платформера (games\demo),
# у каждого начало уровня с фонами, врагами и светом.
# Во время замера ничего не нажимай и не трогай мышь: окно само закроется.

param(
    [string]$Gpu = "radeon",
    [int]$Seconds = 20,
    [switch]$Demo
)

$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$Root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $Root "dist\reyvec-sandbox.exe"

if (-not (Test-Path $exe)) {
    Write-Host "Песочница ещё не собрана. Сначала запусти update.bat." -ForegroundColor Yellow
    exit 1
}

# Сцены замера 10.1: полигон физики, комната логики, первая комната.
$scenes = @(
    "scenes\physics-polygon.rscene",
    "scenes\logic-room.rscene",
    "scenes\first-room.rscene"
)
# Уровни демо (Дм.8и) открываются как часть проекта: его экраны, сюжет и правила.
$project = @()
if ($Demo) {
    $scenes = @(
        "games\demo\scenes\les-1.rscene",
        "games\demo\scenes\les-2.rscene",
        "games\demo\scenes\masterskaya-1.rscene",
        "games\demo\scenes\masterskaya-2.rscene"
    )
    $project = @("--project", (Join-Path $Root "games\demo"))
}

$stamp = Get-Date -Format "yyyy-MM-dd_HH-mm"
$safeGpu = ($Gpu -replace '[^\w-]', '_')
$kind = if ($Demo) { "demo-" } else { "" }
$out = Join-Path $Root "dist\zamer-$kind$safeGpu-$stamp.txt"
$what = if ($Demo) { "Замер демо" } else { "Замер 2D" }
"$what, $(Get-Date -Format 'yyyy-MM-dd HH:mm'), видеокарта «$Gpu», по $Seconds с на сцену, без вертикальной синхронизации" |
    Out-File -FilePath $out -Encoding utf8
$versionFile = Join-Path $Root "dist\version.txt"
if (Test-Path $versionFile) {
    Get-Content $versionFile | Out-File -FilePath $out -Encoding utf8 -Append
}

Set-Location $Root
$failed = 0
foreach ($scene in $scenes) {
    Write-Host "Меряю $scene ($Seconds с)..." -ForegroundColor Cyan
    & $exe --gpu $Gpu --no-vsync --no-tracy --no-hot-reload --no-menu --maximized @project `
        --scene-file (Join-Path $Root $scene) --seconds $Seconds --report $out
    if ($LASTEXITCODE -ne 0) {
        $failed++
        "$scene | ошибка запуска, код $LASTEXITCODE (подробности в dist\reyvec.log)" |
            Out-File -FilePath $out -Encoding utf8 -Append
    }
}

Write-Host ""
Get-Content $out | ForEach-Object { Write-Host "  $_" }
Write-Host ""
if ($failed -gt 0) {
    Write-Host "Не открылось сцен: $failed. Пришли Claude этот файл и dist\reyvec.log:" -ForegroundColor Yellow
} else {
    Write-Host "Готово. Пришли Claude этот файл:" -ForegroundColor Green
}
Write-Host "  $out"
exit $failed

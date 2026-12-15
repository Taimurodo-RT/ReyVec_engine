# Замер стенда IsoClay (этап С.0, docs/roadmap/isoclay.md): открывает сцену
# scenes\3d\modeller-bench.rspace на выбранной видеокарте; песочница сама ставит камеру у
# каждой из 15 моделей с четырёх точек, в пяти режимах, и дописывает таблицу в файл
# dist\zamer-isoclay-*.txt. Окно закрывается само.
# Запуск: tools\zamer-isoclay.bat (RTX 5080), tools\zamer-isoclay.bat -Gpu radeon.
# Во время замера ничего не нажимай и не трогай мышь. Идёт 6–18 минут; цифры дописываются
# в файл после каждой модели, так что окно, закрытое раньше конца, не уносит всё.

param(
    [string]$Gpu = "5080"
)

$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$Root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $Root "dist\reyvec-sandbox.exe"

if (-not (Test-Path $exe)) {
    Write-Host "Песочница ещё не собрана. Сначала запусти update.bat." -ForegroundColor Yellow
    exit 1
}

$stamp = Get-Date -Format "yyyy-MM-dd_HH-mm"
$safeGpu = ($Gpu -replace '[^\w-]', '_')
$out = Join-Path $Root "dist\zamer-isoclay-$safeGpu-$stamp.txt"
"Замер IsoClay, $(Get-Date -Format 'yyyy-MM-dd HH:mm'), видеокарта «$Gpu», окно на весь экран, без вертикальной синхронизации" |
    Out-File -FilePath $out -Encoding utf8
$versionFile = Join-Path $Root "dist\version.txt"
if (Test-Path $versionFile) {
    Get-Content $versionFile | Out-File -FilePath $out -Encoding utf8 -Append
}

Set-Location $Root
Write-Host "Меряю стенд IsoClay: 15 моделей, 4 точки, 6 режимов (6–18 минут, окно закроется само)..." -ForegroundColor Cyan
& $exe --gpu $Gpu --no-vsync --no-tracy --no-hot-reload --maximized `
    --space-file (Join-Path $Root "scenes\3d\modeller-bench.rspace") `
    --isoclay-bench $out --report $out
$code = $LASTEXITCODE

Write-Host ""
Get-Content $out | ForEach-Object { Write-Host "  $_" }
Write-Host ""
if ($code -ne 0) {
    Write-Host "Замер не дошёл до конца (код $code). Пришли Claude этот файл и dist\reyvec.log:" -ForegroundColor Yellow
} else {
    Write-Host "Готово. Пришли Claude этот файл:" -ForegroundColor Green
}
Write-Host "  $out"
exit $code

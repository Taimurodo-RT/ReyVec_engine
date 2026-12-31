# Замер 3D «лучи против треугольников» (Тр.0, docs/roadmap/treugolniki.md): по очереди
# открывает сцены 3D, в каждой меряет оба режима рисования — сначала с камеры из файла
# сцены (камера стоит), потом в полёте — и складывает всё в одну таблицу с временем
# каждого прохода видеокарты. Снимки обоих режимов кладутся рядом, чтобы сравнить вид.
# Запуск: tools\zamer-3d.bat (RTX 5080), tools\zamer-3d.bat -Gpu radeon,
# tools\zamer-3d.bat -Scenes fabrika,houses -Seconds 5,
# tools\zamer-3d.bat -Extra "C:\путь\bistro-exterior.rspace" (сцены не из репозитория).
# Во время замера ничего не нажимай и не трогай мышь: окна закрываются сами.

param(
    [string]$Gpu = "5080",
    [int]$Seconds = 8,
    [string[]]$Scenes = @("fabrika", "houses", "cliffs", "blocks", "factory", "hills", "trees", "mestnost", "warehouse", "world"),
    [string[]]$Extra = @()
)

$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$Root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $Root "dist\reyvec-sandbox.exe"

if (-not (Test-Path $exe)) {
    Write-Host "Песочница ещё не собрана. Сначала запусти update.bat." -ForegroundColor Yellow
    exit 1
}

# Один сценарий на сцену: оба режима, камера стоит и камера летит, снимок каждого режима.
$steps = @"
# Замер 3D (scripts\zamer-3d.ps1): режим «лучи», потом «треугольники».
ждать 3
режим лучи
камера дом
ждать 2
снимок luchi
замер $Seconds лучи, камера стоит
полёт $Seconds вперёд 10 поворот 60 лучи, полёт
режим треугольники
ждать сетки
камера дом
ждать 2
снимок treugolniki
замер $Seconds треугольники, камера стоит
полёт $Seconds вперёд 10 поворот 60 треугольники, полёт
режим лучи
"@

$stamp = Get-Date -Format "yyyy-MM-dd_HH-mm"
$safeGpu = ($Gpu -replace '[^\w-]', '_')
$dir = Join-Path $Root "dist\zamer-3d-$safeGpu-$stamp"
New-Item -ItemType Directory -Force -Path $dir | Out-Null
$scenarioFile = Join-Path $dir "scenariy.txt"
[System.IO.File]::WriteAllText($scenarioFile, $steps, (New-Object System.Text.UTF8Encoding($true)))

$files = @()
# Через -File список «a,b» приходит одной строкой: делим по запятым сами.
$Scenes = @($Scenes | ForEach-Object { $_ -split "," } | ForEach-Object { $_.Trim() } | Where-Object { $_ })
foreach ($s in $Scenes) {
    $files += Join-Path $Root "scenes\3d\$s.rspace"
}
$files += $Extra

$out = Join-Path $dir "itog.txt"
$csv = Join-Path $dir "prohody.csv"
"Замер 3D, $(Get-Date -Format 'yyyy-MM-dd HH:mm'), видеокарта «$Gpu», по $Seconds с на замер, без вертикальной синхронизации" |
    Out-File -FilePath $out -Encoding utf8
$versionFile = Join-Path $Root "dist\version.txt"
if (Test-Path $versionFile) {
    Get-Content $versionFile | Out-File -FilePath $out -Encoding utf8 -Append
}
"сцена;замер;проход;мс" | Out-File -FilePath $csv -Encoding utf8

Set-Location $Root
$failed = 0
foreach ($file in $files) {
    $name = [System.IO.Path]::GetFileNameWithoutExtension($file)
    if (-not (Test-Path $file)) {
        "" | Out-File -FilePath $out -Encoding utf8 -Append
        "$name | файла нет: $file" | Out-File -FilePath $out -Encoding utf8 -Append
        $failed++
        continue
    }
    $sceneDir = Join-Path $dir $name
    Write-Host "Меряю $name..." -ForegroundColor Cyan
    & $exe --gpu $Gpu --no-vsync --no-tracy --no-hot-reload --no-menu --maximized `
        --space-file $file --scenario $scenarioFile --out $sceneDir
    $code = $LASTEXITCODE
    "" | Out-File -FilePath $out -Encoding utf8 -Append
    $result = Join-Path $sceneDir "result.json"
    if (-not (Test-Path $result)) {
        "$name | ошибка запуска, код $code (подробности в dist\reyvec.log)" |
            Out-File -FilePath $out -Encoding utf8 -Append
        $failed++
        continue
    }
    $json = [System.IO.File]::ReadAllText($result, [System.Text.Encoding]::UTF8) | ConvertFrom-Json
    if (-not $json.ok) {
        "$name | сценарий остановился: $($json.error)" | Out-File -FilePath $out -Encoding utf8 -Append
        $failed++
    }
    "$name" | Out-File -FilePath $out -Encoding utf8 -Append
    foreach ($step in $json.steps) {
        if (-not $step.pace) { continue }
        $gpuMean = if ($null -ne $step.gpu_mean_ms) { "{0:N2}" -f $step.gpu_mean_ms } else { "?" }
        $gpuWorst = if ($null -ne $step.gpu_worst_ms) { "{0:N2}" -f $step.gpu_worst_ms } else { "?" }
        $line = "  {0,-30} видеокарта {1} мс (худший {2}), кадр {3:N2} мс, 1 % худших {4:N2} мс, {5:N0} FPS" -f `
            $step.name, $gpuMean, $gpuWorst, $step.pace.median_ms, $step.pace.p99_ms, $step.pace.fps
        $line | Out-File -FilePath $out -Encoding utf8 -Append
        if ($step.passes) {
            # Пять самых дорогих проходов — в итог, все — в prohody.csv.
            $top = $step.passes | Sort-Object -Property ms -Descending | Select-Object -First 5
            $parts = $top | ForEach-Object { "{0} {1:N2}" -f $_.pass, $_.ms }
            "      дороже всего: $($parts -join ', ')" | Out-File -FilePath $out -Encoding utf8 -Append
            foreach ($p in $step.passes) {
                $ms = ([double]$p.ms).ToString("0.000", [System.Globalization.CultureInfo]::InvariantCulture)
                "$name;$($step.name);$($p.pass);$ms" | Out-File -FilePath $csv -Encoding utf8 -Append
            }
        }
    }
}

Write-Host ""
Get-Content $out | ForEach-Object { Write-Host "  $_" }
Write-Host ""
if ($failed -gt 0) {
    Write-Host "Не вышло сцен: $failed. Пришли Claude эту папку и dist\reyvec.log:" -ForegroundColor Yellow
} else {
    Write-Host "Готово. Итог, таблица проходов и снимки обоих режимов в папке:" -ForegroundColor Green
}
Write-Host "  $dir"
exit $failed

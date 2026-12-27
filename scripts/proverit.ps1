# Проверить всё (сценарии): редактор и игра сами проходят шаги из games\*\tests\scenarios на
# обеих видеокартах. Итог — папка dist\proverki\<время>: снимки, result.json и otchet.txt
# с ошибками, скоростью и сравнением с прошлой проверкой.
# Запуск: tools\proverit.bat, tools\proverit.bat -Gpu radeon, tools\proverit.bat -Only nachalo.
# -Bin target\release — взять программы не из dist, а из другой папки.
# -Fast — игра проходит сценарии ровным шагом 60 и без vsync, так быстро, как рисует
#   видеокарта (Бп.3); -Hidden — окна игры не видно. Редактор пока идёт обычным темпом.
# Мышь и клавиатура не нужны, окна ввод человека не слушают и сами закрываются.

param(
    [string[]]$Gpu = @("radeon", "5080"),
    [string]$Only = "",
    [string]$Bin = "dist",
    [int]$Seconds = 120,
    [switch]$Fast,
    [switch]$Hidden
)

$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root
$exes = @{
    game = Join-Path $Root "$Bin\reyvec-sandbox.exe"
    editor = Join-Path $Root "$Bin\reyvec-editor.exe"
}
foreach ($exe in $exes.Values) {
    if (-not (Test-Path $exe)) {
        Write-Host "Нет программы $exe. Сначала запусти update.bat." -ForegroundColor Yellow
        exit 1
    }
}
# «-Gpu radeon,5080» из .bat приходит одной строкой.
$Gpu = @($Gpu | ForEach-Object { $_ -split "," } | Where-Object { $_ })

# Сценарии игры лежат в tests\scenarios проекта, сценарии редактора — в tests\scenarios\editor.
$jobs = @()
foreach ($project in Get-ChildItem (Join-Path $Root "games") -Directory) {
    $dir = Join-Path $project.FullName "tests\scenarios"
    foreach ($kind in "game", "editor") {
        $from = if ($kind -eq "editor") { Join-Path $dir "editor" } else { $dir }
        if (-not (Test-Path $from)) { continue }
        foreach ($f in Get-ChildItem $from -Filter *.txt -File) {
            if ($Only -and $f.BaseName -ne $Only) { continue }
            $jobs += @{ Kind = $kind; Project = $project.FullName; File = $f.FullName; Name = "$($project.Name)-$kind-$($f.BaseName)" }
        }
    }
}
if ($jobs.Count -eq 0) {
    Write-Host "Сценариев нет: ищу в games\*\tests\scenarios." -ForegroundColor Yellow
    exit 1
}

$all = Join-Path $Root "dist\proverki"
$out = Join-Path $all (Get-Date -Format "yyyy-MM-dd_HH-mm-ss")
New-Item -ItemType Directory -Force $out | Out-Null
$report = Join-Path $out "otchet.txt"
function Write-Line([string]$text, [string]$color = "Gray") {
    Write-Host $text -ForegroundColor $color
    $text | Out-File -FilePath $report -Encoding utf8 -Append
}
function Read-Result([string]$path) {
    if (-not (Test-Path -LiteralPath $path)) { return $null }
    try { return Get-Content -LiteralPath $path -Raw -Encoding UTF8 | ConvertFrom-Json } catch { return $null }
}
# Прошлый прогон этого сценария на этой видеокарте: самая новая папка, где он прошёл.
function Find-Before([string]$name) {
    foreach ($d in Get-ChildItem $all -Directory | Where-Object { $_.FullName -ne $out } | Sort-Object Name -Descending) {
        $r = Read-Result (Join-Path $d.FullName "$name\result.json")
        if ($r -and $r.ok) { return $r }
    }
    return $null
}

$started = Get-Date
$mode = @(); if ($Fast) { $mode += "быстро" }; if ($Hidden) { $mode += "без окна" }
$modeText = if ($mode.Count -gt 0) { ", " + ($mode -join ", ") } else { "" }
Write-Line "Проверка сценариями, $($started.ToString('yyyy-MM-dd HH:mm')), программы из $Bin$modeText"
$versionFile = Join-Path $Root "$Bin\version.txt"
if (Test-Path $versionFile) { Get-Content $versionFile -Encoding UTF8 | ForEach-Object { Write-Line "  $_" } }

$failed = 0
$slower = 0
foreach ($g in $Gpu) {
    Write-Line ""
    Write-Line "Видеокарта «$g»" "Cyan"
    foreach ($j in $jobs) {
        $name = "$($j.Name)-$($g -replace '[^\w-]', '_')"
        $dir = Join-Path $out $name
        New-Item -ItemType Directory -Force $dir | Out-Null
        $more = @()
        if ($j.Kind -eq "game") {
            $more += "--no-tracy"
            if ($Fast) { $more += "--fast" }
            if ($Hidden) { $more += "--hidden" }
        }
        # Запись в stderr — не ошибка скрипта: итог говорит код выхода и result.json.
        $ErrorActionPreference = "Continue"
        & $exes[$j.Kind] --project $j.Project --gpu $g --scenario $j.File --out $dir --seconds $Seconds @more *> (Join-Path $dir "vyvod.log")
        $code = $LASTEXITCODE
        $ErrorActionPreference = "Stop"
        $r = Read-Result (Join-Path $dir "result.json")
        if ($code -eq 0 -and $r -and $r.ok) {
            $speed = if ($r.speed -and $r.fixed_fps) { " (в {0:0.0} раза быстрее жизни)" -f $r.speed } else { "" }
            Write-Line "  прошёл: $($j.Name)$speed" "Green"
        } else {
            $failed++
            $why = if ($r -and $r.error) { $r.error } elseif ($r) { "не успел за $Seconds с" } else { "программа закрылась без итога" }
            Write-Line "  ОШИБКА: $($j.Name), код $code, $why" "Red"
        }
        if (-not $r) { continue }
        $before = Find-Before $name
        foreach ($s in $r.steps | Where-Object { $_.pace }) {
            $line = "    {0}: {1:0} кадров/с, обычный {2:0.0} мс, 1 % худших {3:0.0} мс" -f $s.name, $s.pace.fps, $s.pace.median_ms, $s.pace.p99_ms
            if ($null -ne $s.gpu_ms) {
                $line += ", видеокарта {0:0.00} мс" -f $s.gpu_ms
                $old = if ($before) { $before.steps | Where-Object { $_.pace -and $_.name -eq $s.name } | Select-Object -First 1 }
                if ($old -and $null -ne $old.gpu_ms) {
                    $line += " (было {0:0.00})" -f $old.gpu_ms
                    # Мелкая разница — шум частот видеокарты.
                    if ($s.gpu_ms -gt $old.gpu_ms * 1.25 -and $s.gpu_ms - $old.gpu_ms -gt 0.3) {
                        $slower++
                        $line += " МЕДЛЕННЕЕ"
                    }
                }
            }
            Write-Line $line
        }
        foreach ($p in @($r.log_problems | Where-Object { $_ } | Select-Object -Unique -First 10)) { Write-Line "    журнал: $p" "Yellow" }
    }
}

Write-Line ""
# Сбои драйвера видеокарты в журнале Windows за время проверки.
$driver = @()
try {
    $driver = @(Get-WinEvent -FilterHashtable @{ LogName = "System"; StartTime = $started } -ErrorAction Stop |
        Where-Object { $_.ProviderName -match "nvlddmkm|amdkmdag|amdwddmg" -or ($_.ProviderName -eq "Display" -and $_.Id -eq 4101) })
} catch { }
foreach ($e in $driver) { Write-Line "Драйвер: $($e.TimeCreated.ToString('HH:mm:ss')) $($e.ProviderName), событие $($e.Id)" "Red" }
if ($driver.Count -eq 0) { Write-Line "Сбоев драйвера за время проверки нет." }
if ($slower -gt 0) { Write-Line "Стало медленнее прошлого раза: $slower" "Yellow" }
if ($failed -gt 0) { Write-Line "Не прошло сценариев: $failed" "Red" } else { Write-Line "Все сценарии прошли." "Green" }
Write-Host "Итог: $out"
if ($failed -gt 0 -or $driver.Count -gt 0) { exit 1 }
exit 0

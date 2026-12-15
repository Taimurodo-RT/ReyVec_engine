# Запускает собранный редактор моделей IsoClay из папки dist.
# Все параметры передаются ему как есть, например: tools\isoclay.bat scenes\3d\models\кузница\ведро.rshape

$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$Root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $Root "dist\isoclay.exe"

if (-not (Test-Path $exe)) {
    Write-Host "IsoClay ещё не собран. Сначала запусти update.bat." -ForegroundColor Yellow
    exit 1
}

$versionFile = Join-Path $Root "dist\version.txt"
if (Test-Path $versionFile) {
    Get-Content $versionFile | ForEach-Object { Write-Host "  $_" -ForegroundColor DarkGray }
}

# Модели ищутся в scenes\3d\models от папки репозитория.
Push-Location $Root
try {
    & $exe @args
    $code = $LASTEXITCODE
} finally {
    Pop-Location
}
if ($code -ne 0) {
    Write-Host "IsoClay завершился с ошибкой (код $code). Пришли Claude файл dist\isoclay.log." -ForegroundColor Yellow
}
exit $code

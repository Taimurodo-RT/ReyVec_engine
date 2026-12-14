# Разговор с жителями диалоговой системы (Рч.1) в окне консоли.
# Собирает консоль dlg (первый раз около минуты) и запускает её на демо-деревнях.
# Параметры: -Lang en — английский набор содержимого; -Lang ru-test — Слобода, мир для грамматики.

param([string]$Lang = "ru")

[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
[Console]::InputEncoding = [System.Text.Encoding]::UTF8
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root

$content = Join-Path $Root "engine-content\dialog\$Lang"
if (-not (Test-Path (Join-Path $content "layers.ron"))) {
    Write-Host "Нет набора содержимого $content. Есть: ru, en, ru-test." -ForegroundColor Yellow
    exit 1
}

# cargo пишет обычный ход сборки в stderr: это не ошибка, поэтому без Stop.
$ErrorActionPreference = "Continue"
Write-Host "Собираю консоль разговоров..." -ForegroundColor DarkGray
& cargo build --release --quiet -p dlg-testkit --bin dlg
if ($LASTEXITCODE -ne 0) {
    Write-Host "Сборка не удалась. Сначала запусти update.bat; если не помогло — пришли этот текст Claude." -ForegroundColor Yellow
    exit 1
}

Write-Host "Команды: :who — кто есть, :talk стражник — начать разговор, :trace — почему так ответил, :q — выход." -ForegroundColor Cyan
& (Join-Path $Root "target\release\dlg.exe") $content
exit $LASTEXITCODE

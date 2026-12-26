# Модели из Unreal в .glb. Просит выбрать проект (.uproject), находит подходящий Unreal и
# запускает его без окна: выгружает scripts\unreal_export.py. Модели ложатся в
# dist\unreal\<проект>, их видно в IsoClay в окне «Открыть». Проект не меняется.
#
#   tools\unreal.bat                          выбрать проект мышью
#   tools\unreal.bat -Project D:\a\a.uproject
#   -NoAnims   без анимаций (быстрее)
#   -Again     выгрузить заново то, что уже выгружено

param(
    [string]$Project = "",
    [switch]$NoAnims,
    [switch]$Again
)

$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$Root = Split-Path -Parent $PSScriptRoot

function Stop-With([string]$text) {
    Write-Host $text -ForegroundColor Yellow
    exit 1
}

if (-not $Project) {
    Add-Type -AssemblyName System.Windows.Forms
    $dialog = New-Object System.Windows.Forms.OpenFileDialog
    $dialog.Title = "Проект Unreal, из которого взять модели"
    $dialog.Filter = "Проект Unreal (*.uproject)|*.uproject"
    $usual = Join-Path ([Environment]::GetFolderPath("MyDocuments")) "Unreal Projects"
    if (Test-Path $usual) { $dialog.InitialDirectory = $usual }
    if ($dialog.ShowDialog() -ne [System.Windows.Forms.DialogResult]::OK) { Stop-With "Проект не выбран." }
    $Project = $dialog.FileName
}
if (-not (Test-Path -LiteralPath $Project -PathType Leaf)) { Stop-With "Нет файла $Project" }
$Project = (Resolve-Path -LiteralPath $Project).ProviderPath

# --- Какой Unreal --------------------------------------------------------------------------

# Установленные версии: «5.8» → папка.
function Get-Engines {
    $found = @{}
    $list = Join-Path $env:ProgramData "Epic\UnrealEngineLauncher\LauncherInstalled.dat"
    if (Test-Path $list) {
        foreach ($i in (Get-Content -LiteralPath $list -Raw -Encoding UTF8 | ConvertFrom-Json).InstallationList) {
            if ("$($i.AppName)" -match '^UE_(\d+\.\d+)$') { $found[$Matches[1]] = $i.InstallLocation }
        }
    }
    $key = "HKLM:\SOFTWARE\EpicGames\Unreal Engine"
    if (Test-Path $key) {
        foreach ($k in Get-ChildItem $key) {
            $dir = (Get-ItemProperty $k.PSPath).InstalledDirectory
            if ($dir) { $found[$k.PSChildName] = $dir }
        }
    }
    $good = @{}
    foreach ($v in $found.Keys) {
        $exe = Join-Path $found[$v] "Engine\Binaries\Win64\UnrealEditor-Cmd.exe"
        if (($v -match '^5\.\d+$') -and (Test-Path -LiteralPath $exe)) { $good[$v] = $exe }
    }
    return $good
}

$engines = Get-Engines
if ($engines.Count -eq 0) { Stop-With "Unreal 5 не нашёлся. Он должен быть установлен через Epic Games Launcher." }
$wanted = "$((Get-Content -LiteralPath $Project -Raw -Encoding UTF8 | ConvertFrom-Json).EngineAssociation)"
if ($engines.ContainsKey($wanted)) {
    $version = $wanted
} else {
    # Проект старее или собран своим Unreal: берём самый новый, он читает старые файлы.
    $version = $engines.Keys | Sort-Object { [version]$_ } | Select-Object -Last 1
    Write-Host "Проект сделан в Unreal «$wanted», такого нет: беру $version." -ForegroundColor Yellow
}

# --- Выгрузка ------------------------------------------------------------------------------

$name = [IO.Path]::GetFileNameWithoutExtension($Project)
$out = Join-Path $Root "dist\unreal\$name"
if ($Again -and (Test-Path -LiteralPath $out)) { Remove-Item -LiteralPath $out -Recurse -Force }
New-Item -ItemType Directory -Force -Path $out | Out-Null

# Пробелы в пути к скрипту Unreal принимает за его параметры: копия лежит там, где их нет.
$plain = Join-Path $env:ProgramData "ReyVec"
New-Item -ItemType Directory -Force -Path $plain | Out-Null
$exporter = Join-Path $plain "unreal_export.py"
Copy-Item -LiteralPath (Join-Path $PSScriptRoot "unreal_export.py") -Destination $exporter -Force
$exporter = $exporter.Replace("\", "/")
$log = Join-Path $Root "dist\unreal.log"

$env:REYVEC_OUT = $out
$env:REYVEC_ANIMS = if ($NoAnims) { "0" } else { "1" }
$env:REYVEC_LIMIT = "16384"

Write-Host "Unreal $version, проект $name"
Write-Host "Модели лягут в $out"
Write-Host "Первые минуты Unreal готовит шейдеры и молчит, это нормально. Окно можно закрыть: в следующий раз продолжит с того же места."
Write-Host ""

$finished = $false
$shown = ""
$options = @(
    "`"$Project`"", "-run=pythonscript", "-script=$exporter",
    "-EnablePlugins=GLTFExporter,PythonScriptPlugin",
    # Без рисования материалы не превратить в картинки.
    "-AllowCommandletRendering",
    "-unattended", "-nosplash", "-nopause", "-stdout", "-UTF8Output"
)
$info = New-Object System.Diagnostics.ProcessStartInfo $engines[$version], ($options -join " ")
$info.UseShellExecute = $false
$info.RedirectStandardOutput = $true
$info.StandardOutputEncoding = [System.Text.Encoding]::UTF8
$writer = New-Object System.IO.StreamWriter $log, $false, (New-Object System.Text.UTF8Encoding $true)
$p = [System.Diagnostics.Process]::Start($info)
try {
    while ($null -ne ($line = $p.StandardOutput.ReadLine())) {
        $writer.WriteLine($line)
        if ($line -match 'ReyVec: (.*)$') {
            # Одну строку Unreal может напечатать дважды: в журнал и в консоль.
            $text = $Matches[1]
            if ($text -eq "ГОТОВО") { $finished = $true } elseif ($text -ne $shown) { Write-Host "  $text" }
            $shown = $text
        }
    }
    $p.WaitForExit()
} finally {
    $writer.Dispose()
}

Write-Host ""
# Код выхода Unreal не годится: он не ноль и при посторонних ошибках проекта.
if (-not $finished) {
    Stop-With "Unreal не дошёл до конца. Пришли Claude файл dist\unreal.log. То, что успело выгрузиться, лежит в $out"
}
Write-Host "Готово. Открой IsoClay, «Открыть»: модели из Unreal начинаются с «$name/»." -ForegroundColor Green
Write-Host "Что не вышло, записано в $(Join-Path $out 'otchet.txt')"
exit 0

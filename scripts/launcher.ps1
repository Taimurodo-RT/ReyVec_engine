# Лаунчер ReyVec: одно окно с кнопками вместо кучи батников.
# Показывает, какая версия собрана и что нового в main, список открытых PR для проверки
# и кнопки «обновить», «запустить», «замерить». Каждая кнопка открывает тот же батник,
# что и раньше, в своём окне консоли: батники остаются главным путём и работают без лаунчера.
#
# Запуск: двойной щелчок по launcher.bat в корне репозитория.
# Параметры:
#   -SelfTest  собрать окно и проверить кнопки, не показывая окно (проверка в CI).

param([switch]$SelfTest)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root
$Dist = Join-Path $Root "dist"
$LogFile = Join-Path $Dist "launcher.log"

Add-Type -AssemblyName PresentationFramework, PresentationCore, WindowsBase, System.Xaml

function Write-Log([string]$Text) {
    try {
        New-Item -ItemType Directory -Force -Path $Dist | Out-Null
        $line = (Get-Date -Format "yyyy-MM-dd HH:mm:ss") + "  " + $Text
        [System.IO.File]::AppendAllText($LogFile, $line + "`r`n", (New-Object System.Text.UTF8Encoding($false)))
    } catch { }
}

function Show-Error([string]$Text) {
    Write-Log "ОШИБКА: $Text"
    if (-not $SelfTest) {
        [void][System.Windows.MessageBox]::Show($Text, "Лаунчер ReyVec", "OK", "Error")
    }
}

# Окно лаунчера открывается без консоли: любая непойманная ошибка показывается сообщением
# и пишется в dist\launcher.log, а не пропадает молча.
trap {
    Write-Host "launcher error: $($_.Exception.Message)" -ForegroundColor Red
    Show-Error ("Лаунчер не смог открыться: " + $_.Exception.Message + "`nНапиши Claude, приложи dist\launcher.log.")
    exit 1
}

# --- Что умеет лаунчер: кнопки по группам ---------------------------------------------
# Bat — батник в корне, Args — его параметры, Needs — программа в dist, без которой
# кнопка неактивна, Lock — кнопка запускает программу из dist (во время обновления нельзя).

$Actions = @(
    @{ Group = "run"; Title = "Песочница"; Hint = "Сцены движка, всё новое видно здесь"; Bat = "run.bat"; Args = ""; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "run"; Title = "Демо-игра"; Hint = "Платформер «Лес и мастерская» с меню"; Bat = "run.bat"; Args = "--project games\demo"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "run"; Title = "Демо-новелла"; Hint = "«Лесная тропа»: два пути, две концовки, язык в настройках"; Bat = "run.bat"; Args = "--project games\novella"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "run"; Title = "Витрина"; Hint = "Приложение из папки games\vitrina"; Bat = "run.bat"; Args = "--project games\vitrina"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "run"; Title = "Редактор"; Hint = "Редактор движка"; Bat = "tools\editor.bat"; Args = ""; Needs = "reyvec-editor.exe"; Lock = $true },
    @{ Group = "run"; Title = "IsoClay"; Hint = "Редактор 3D-моделей"; Bat = "tools\isoclay.bat"; Args = ""; Needs = "isoclay.exe"; Lock = $true },
    @{ Group = "run"; Title = "Разговоры с жителями"; Hint = "Диалоги в окне консоли"; Bat = "tools\rech.bat"; Args = ""; Needs = ""; Lock = $true },

    @{ Group = "zamer"; Title = "2D на Radeon"; Hint = "Три сцены по 20 секунд"; Bat = "tools\zamer.bat"; Args = ""; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "zamer"; Title = "2D на RTX 5080"; Hint = "Три сцены по 20 секунд"; Bat = "tools\zamer.bat"; Args = "-Gpu 5080"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "zamer"; Title = "Демо на Radeon"; Hint = "Четыре уровня демо"; Bat = "tools\zamer.bat"; Args = "-Demo"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "zamer"; Title = "Демо на RTX 5080"; Hint = "Четыре уровня демо"; Bat = "tools\zamer.bat"; Args = "-Demo -Gpu 5080"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "zamer"; Title = "IsoClay на RTX 5080"; Hint = "Стенд моделей, 5–15 минут"; Bat = "tools\zamer-isoclay.bat"; Args = ""; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "zamer"; Title = "IsoClay на Radeon"; Hint = "Стенд моделей, 5–15 минут"; Bat = "tools\zamer-isoclay.bat"; Args = "-Gpu radeon"; Needs = "reyvec-sandbox.exe"; Lock = $true },

    @{ Group = "misc"; Title = "Проверить всё"; Hint = "Редактор и игра сами проходят шаги, 2 минуты"; Bat = "tools\proverit.bat"; Args = ""; Needs = "reyvec-editor.exe"; Lock = $true },
    @{ Group = "misc"; Title = "Проверить всё быстро"; Hint = "То же ровным шагом, игра без окна, во много раз быстрее"; Bat = "tools\proverit.bat"; Args = "-Fast -Hidden"; Needs = "reyvec-editor.exe"; Lock = $true },
    @{ Group = "misc"; Title = "Боты: пять привычек"; Hint = "Арена 20 раз каждым ботом, отчёт, где застревал"; Bat = "run.bat"; Args = "--bots scenes\vitrina\arena-1.rscene 20 all"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "misc"; Title = "Баланс оружия"; Hint = "Арена с каждым оружием 50 раз: какое лучше"; Bat = "run.bat"; Args = "--balance scenes\vitrina\arena-1.rscene 50"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "misc"; Title = "Прогон экономики"; Hint = "Рынок демо на 100 дней: цены и нехватки"; Bat = "run.bat"; Args = "--economy games\demo 100"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "misc"; Title = "Цепочки крафта"; Hint = "Рецепты демо деревом до сырья и где цепочка рвётся"; Bat = "run.bat"; Args = "--craft games\demo"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "misc"; Title = "Уровни героя"; Hint = "Кривая опыта демо: шаги, награды, сколько чучел бить"; Bat = "run.bat"; Args = "--levels games\demo 5"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "misc"; Title = "Сохранение игры"; Hint = "Сохранение демо таблицей: уровень, герой, вещи и память игры"; Bat = "run.bat"; Args = "--save games\demo"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "misc"; Title = "Энциклопедия мира"; Hint = "Персонажи, места, вещи демо и где каждый упомянут"; Bat = "run.bat"; Args = "--lore games\demo"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "misc"; Title = "Следы решений"; Hint = "Где каждый флаг сюжета демо ставится и где читается"; Bat = "run.bat"; Args = "--decisions games\demo"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "misc"; Title = "Сутки мира"; Hint = "Распорядок кузнеца и Петьки по часам: кто где, кто с кем встречается"; Bat = "run.bat"; Args = "--timeline ."; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "misc"; Title = "Разговор при разных решениях"; Hint = "Прощание мастера: ответ «вернусь» и «нет» рядом"; Bat = "run.bat"; Args = "--talk games\demo master.proshchanie vs pick=2"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "misc"; Title = "Шкаф: четыре состояния"; Hint = "Один файл модели: закрыт, открыт, пустой, заполненный"; Bat = "run.bat"; Args = "--space-file scenes\3d\states.rspace"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "misc"; Title = "Спрайты шкафа: 8 сторон"; Hint = "Каждый шкаф сцены состояний снят по кругу на прозрачном фоне: картинки в target\release\snapshots\спрайты\states, общий лист лист.png"; Bat = "run.bat"; Args = "--sprites scenes\3d\states.rspace 8"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "misc"; Title = "Значки шкафов"; Hint = "Значок 128x128 каждого шкафа сцены состояний на три четверти: target\release\snapshots\значки\states"; Bat = "run.bat"; Args = "--icons scenes\3d\states.rspace"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "misc"; Title = "Кисти мира: склад и пожар"; Hint = "Зоны заполнены кистями: склад новый и через 30 лет, след пожара"; Bat = "run.bat"; Args = "--space-file scenes\3d\brushes.rspace"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "misc"; Title = "Карта цветами: склады по картинке"; Hint = "Зоны уровня из PNG: каждый цвет картинки - своя кисть"; Bat = "run.bat"; Args = "--space-file scenes\3d\brush-map.rspace"; Needs = "target\release\reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "misc"; Title = "200 жителей"; Hint = "Фабрика жителей: семьи, дома, работа по таблицам «Профессии» и «Имена»"; Bat = "run.bat"; Args = "--residents games\demo 200"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "misc"; Title = "Город за месяц"; Hint = "200 жителей живут 30 дней без игрока: смены работы, переезды, ссоры, журнал"; Bat = "run.bat"; Args = "--town games\demo 30"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "misc"; Title = "Сутки города"; Hint = "Где 200 жителей в каждый час: утром улицы полны, ночью пусто"; Bat = "run.bat"; Args = "--town-day games\demo"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "misc"; Title = "Фракции за месяц"; Hint = "Банды и стража делят районы демо: карта до и после, журнал стычек"; Bat = "run.bat"; Args = "--factions games\demo 30"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "misc"; Title = "Собрать игру в архив"; Hint = "Демо в zip для другого ПК"; Bat = "tools\sobrat-igru.bat"; Args = ""; Needs = ""; Lock = $true },
    @{ Group = "misc"; Title = "Собрать витрину в архив"; Hint = "Приложение games\vitrina в zip"; Bat = "tools\sobrat-igru.bat"; Args = "-Game games\vitrina -ExeName vitrina"; Needs = ""; Lock = $true },
    @{ Group = "misc"; Title = "Модели из Unreal"; Hint = "Выбрать проект, модели появятся в IsoClay"; Bat = "tools\unreal.bat"; Args = ""; Needs = ""; Lock = $true },
    @{ Group = "misc"; Title = "Папка dist"; Hint = "Собранные программы и журналы"; Special = "dist" },
    @{ Group = "misc"; Title = "Журнал песочницы"; Hint = "dist\reyvec.log — прислать, если упало"; Special = "log" },
    @{ Group = "misc"; Title = "Проверки на ПК"; Hint = "Список того, что ждёт проверки"; Special = "checks" },
    @{ Group = "misc"; Title = "Ярлык на рабочий стол"; Hint = "Открывать лаунчер оттуда"; Special = "shortcut" }
)

$Groups = @(
    @{ Key = "run"; Title = "Запустить" },
    @{ Key = "zamer"; Title = "Замеры" },
    @{ Key = "misc"; Title = "Прочее" }
)

# --- GitHub: адрес репозитория из git -----------------------------------------------------

function Get-RepoSlug {
    $saved = $ErrorActionPreference
    $ErrorActionPreference = "Continue"
    try { $url = (git remote get-url origin 2>$null) } finally { $ErrorActionPreference = $saved }
    if ($url -and ("$url" -match 'github\.com[:/]+([^/]+)/([^/]+?)(\.git)?/?$')) {
        return "$($Matches[1])/$($Matches[2])"
    }
    return "Taimurodo-RT/ReyVec_engine"
}
$RepoSlug = Get-RepoSlug

# --- Окно ---------------------------------------------------------------------------------

$Xaml = @'
<Window xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
        xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml"
        Title="ReyVec" Width="980" Height="760" MinWidth="760" MinHeight="520"
        WindowStartupLocation="CenterScreen" Background="#16181D"
        FontFamily="Segoe UI" FontSize="13" Foreground="#E6E8EE">
  <Window.Resources>
    <Style x:Key="Card" TargetType="Button">
      <Setter Property="Foreground" Value="#E6E8EE"/>
      <Setter Property="Background" Value="#242832"/>
      <Setter Property="BorderBrush" Value="#30353F"/>
      <Setter Property="Width" Value="210"/>
      <Setter Property="Height" Value="58"/>
      <Setter Property="Margin" Value="0,0,10,10"/>
      <Setter Property="Cursor" Value="Hand"/>
      <Setter Property="HorizontalContentAlignment" Value="Left"/>
      <Setter Property="Template">
        <Setter.Value>
          <ControlTemplate TargetType="Button">
            <Border x:Name="b" Background="{TemplateBinding Background}" BorderBrush="{TemplateBinding BorderBrush}"
                    BorderThickness="1" CornerRadius="8" Padding="12,8">
              <ContentPresenter VerticalAlignment="Center" HorizontalAlignment="{TemplateBinding HorizontalContentAlignment}"/>
            </Border>
            <ControlTemplate.Triggers>
              <Trigger Property="IsMouseOver" Value="True">
                <Setter TargetName="b" Property="Background" Value="#2F3542"/>
                <Setter TargetName="b" Property="BorderBrush" Value="#4A90E2"/>
              </Trigger>
              <Trigger Property="IsPressed" Value="True">
                <Setter TargetName="b" Property="Background" Value="#1D2027"/>
              </Trigger>
              <Trigger Property="IsEnabled" Value="False">
                <Setter TargetName="b" Property="Opacity" Value="0.38"/>
              </Trigger>
            </ControlTemplate.Triggers>
          </ControlTemplate>
        </Setter.Value>
      </Setter>
    </Style>
    <Style x:Key="Primary" TargetType="Button" BasedOn="{StaticResource Card}">
      <Setter Property="Background" Value="#2563EB"/>
      <Setter Property="BorderBrush" Value="#3B82F6"/>
      <Setter Property="Foreground" Value="White"/>
    </Style>
    <Style x:Key="Small" TargetType="Button" BasedOn="{StaticResource Card}">
      <Setter Property="Width" Value="Auto"/>
      <Setter Property="Height" Value="30"/>
      <Setter Property="Margin" Value="0,0,8,0"/>
    </Style>
    <Style TargetType="TextBlock">
      <Setter Property="TextWrapping" Value="Wrap"/>
    </Style>
    <Style x:Key="Section" TargetType="TextBlock">
      <Setter Property="FontSize" Value="15"/>
      <Setter Property="FontWeight" Value="SemiBold"/>
      <Setter Property="Margin" Value="0,18,0,10"/>
      <Setter Property="Foreground" Value="#A9B1C2"/>
    </Style>
  </Window.Resources>

  <Grid>
    <Grid.RowDefinitions>
      <RowDefinition Height="*"/>
      <RowDefinition Height="Auto"/>
    </Grid.RowDefinitions>
    <ScrollViewer Grid.Row="0" VerticalScrollBarVisibility="Auto" Padding="24,18,14,8">
      <StackPanel>
        <TextBlock Text="ReyVec" FontSize="26" FontWeight="Bold"/>
        <TextBlock x:Name="Built" Margin="0,4,0,0" Foreground="#A9B1C2"/>
        <TextBlock x:Name="Warn" Margin="0,4,0,0" Foreground="#F5B041" Visibility="Collapsed"/>

        <TextBlock Style="{StaticResource Section}" Text="Обновить"/>
        <Grid>
          <Grid.ColumnDefinitions>
            <ColumnDefinition Width="Auto"/>
            <ColumnDefinition Width="*"/>
          </Grid.ColumnDefinitions>
          <StackPanel Grid.Column="0">
            <Button x:Name="UpdateMain" Style="{StaticResource Primary}">
              <StackPanel>
                <TextBlock Text="Обновить до main" FontWeight="SemiBold"/>
                <TextBlock x:Name="UpdateHint" Text="Скачать свежий код и собрать" FontSize="11" Opacity="0.8"/>
              </StackPanel>
            </Button>
            <Button x:Name="Rebuild" Style="{StaticResource Card}">
              <StackPanel>
                <TextBlock Text="Пересобрать" FontWeight="SemiBold"/>
                <TextBlock Text="Без скачивания, то что есть" FontSize="11" Foreground="#8B93A5"/>
              </StackPanel>
            </Button>
          </StackPanel>
          <Border Grid.Column="1" Background="#1D2027" BorderBrush="#30353F" BorderThickness="1" CornerRadius="8" Padding="12,10" Margin="0,0,10,10">
            <StackPanel>
              <TextBlock Text="Новое в main" FontWeight="SemiBold"/>
              <TextBlock x:Name="News" Margin="0,6,0,0" Foreground="#A9B1C2" Text="Проверяю GitHub..."/>
            </StackPanel>
          </Border>
        </Grid>

        <TextBlock Style="{StaticResource Section}" Text="Проверить PR до слияния"/>
        <Border Background="#1D2027" BorderBrush="#30353F" BorderThickness="1" CornerRadius="8" Padding="10" Margin="0,0,10,0">
          <StackPanel>
            <ListBox x:Name="Prs" Height="170" Background="#1D2027" Foreground="#E6E8EE" BorderThickness="0"
                     ScrollViewer.HorizontalScrollBarVisibility="Disabled"/>
            <StackPanel Orientation="Horizontal" Margin="0,8,0,0">
              <Button x:Name="BuildPr" Style="{StaticResource Small}" IsEnabled="False">
                <TextBlock Text="Собрать выбранный PR" FontWeight="SemiBold"/>
              </Button>
              <Button x:Name="OpenPr" Style="{StaticResource Small}" IsEnabled="False">
                <TextBlock Text="Открыть на GitHub"/>
              </Button>
              <Button x:Name="ReloadPrs" Style="{StaticResource Small}">
                <TextBlock Text="Обновить список"/>
              </Button>
            </StackPanel>
          </StackPanel>
        </Border>

        <StackPanel x:Name="Sections"/>
      </StackPanel>
    </ScrollViewer>
    <Border Grid.Row="1" Background="#1D2027" BorderBrush="#30353F" BorderThickness="0,1,0,0" Padding="24,8">
      <TextBlock x:Name="Status" Foreground="#8B93A5" Text="Готово"/>
    </Border>
  </Grid>
</Window>
'@

$Window = [Windows.Markup.XamlReader]::Parse($Xaml)
$Ui = @{}
foreach ($name in @("Built", "Warn", "UpdateMain", "UpdateHint", "Rebuild", "News", "Prs", "BuildPr", "OpenPr", "ReloadPrs", "Sections", "Status")) {
    $Ui[$name] = $Window.FindName($name)
    if ($null -eq $Ui[$name]) { throw "в окне нет элемента $name" }
}
[System.Windows.Controls.ToolTipService]::SetInitialShowDelay($Window, 0)

# --- Состояние ----------------------------------------------------------------------------

$script:UpdateProcess = $null   # окно обновления, пока оно открыто
$script:StatusJob = $null       # фоновая проверка «что нового в main»
$script:PrJob = $null           # фоновая загрузка списка PR
$script:ActionButtons = @()

function Set-Status([string]$Text) { $Ui.Status.Text = $Text; Write-Log $Text }

function Read-Version {
    $info = @{ Branch = ""; Commit = ""; Built = "" }
    $file = Join-Path $Dist "version.txt"
    if (Test-Path $file) {
        foreach ($line in Get-Content $file -Encoding UTF8) {
            if ($line -match '^branch:\s*(.+)$') { $info.Branch = $Matches[1].Trim() }
            elseif ($line -match '^commit:\s*(.+)$') { $info.Commit = $Matches[1].Trim() }
            elseif ($line -match '^built:\s*(.+)$') { $info.Built = $Matches[1].Trim() }
        }
    }
    return $info
}

function Test-UpdateRunning {
    return ($null -ne $script:UpdateProcess -and -not $script:UpdateProcess.HasExited)
}

function Refresh-Buttons {
    $busy = Test-UpdateRunning
    foreach ($b in $script:ActionButtons) {
        $a = $b.Tag
        $ok = $true
        if ($a.Needs -and -not (Test-Path (Join-Path $Dist $a.Needs))) { $ok = $false }
        if ($a.Lock -and $busy) { $ok = $false }
        $b.IsEnabled = $ok
    }
    $Ui.UpdateMain.IsEnabled = -not $busy
    $Ui.Rebuild.IsEnabled = -not $busy
    $Ui.BuildPr.IsEnabled = (-not $busy) -and ($null -ne $Ui.Prs.SelectedItem)
}

function Refresh-Built {
    $v = Read-Version
    if ($v.Commit) {
        $Ui.Built.Text = "Собрано: ветка $($v.Branch), коммит $($v.Commit), $($v.Built)"
    } else {
        $Ui.Built.Text = "Ещё ничего не собрано: нажми «Обновить до main»."
    }
    if ($v.Branch -and $v.Branch -ne "main") {
        $Ui.Warn.Text = "Сейчас собрана ветка PR, а не main. Когда закончишь проверку, нажми «Обновить до main»."
        $Ui.Warn.Visibility = "Visible"
    } else {
        $Ui.Warn.Visibility = "Collapsed"
    }
}

# Что есть в origin/main и нет в собранной версии. Работает и без сети (-NoFetch).
$StatusScript = {
    param([string]$Root, [string]$Commit, [bool]$NoFetch)
    $ErrorActionPreference = "Continue"
    Set-Location $Root
    $result = @{ Ok = $true; Error = ""; Count = 0; Titles = @() }
    if (-not $NoFetch) {
        git fetch --quiet origin main 2>$null
        if ($LASTEXITCODE -ne 0) { $result.Ok = $false; $result.Error = "не удалось связаться с GitHub" }
    }
    $base = if ($Commit) { $Commit } else { "HEAD" }
    $count = git rev-list --count "$base..origin/main" 2>$null
    if ($LASTEXITCODE -eq 0 -and $count) {
        $result.Count = [int]("$count".Trim())
        $result.Titles = @(git log --format=%s -n 8 "$base..origin/main" 2>$null)
    } elseif ($result.Ok) {
        $result.Ok = $false
        $result.Error = "не удалось сравнить с main"
    }
    return [pscustomobject]$result
}

function Show-News($r) {
    if (-not $r) { $Ui.News.Text = "Не получилось узнать."; return }
    if ($r.Count -gt 0) {
        $lines = @("В main новее на $($r.Count) изм.:")
        foreach ($t in $r.Titles) { $lines += "•  $t" }
        if ($r.Count -gt $r.Titles.Count) { $lines += "…и ещё $($r.Count - $r.Titles.Count)" }
        $Ui.News.Text = ($lines -join "`n")
        $Ui.UpdateHint.Text = "Есть новое: $($r.Count) изм."
    } elseif ($r.Ok) {
        $Ui.News.Text = "Собрана свежая версия, в main ничего нового."
        $Ui.UpdateHint.Text = "Скачать свежий код и собрать"
    } else {
        $Ui.News.Text = "Не получилось узнать: $($r.Error)."
    }
}

function Start-StatusCheck([bool]$NoFetch) {
    if ($script:StatusJob) { return }
    $Ui.News.Text = "Проверяю GitHub..."
    $v = Read-Version
    $script:StatusJob = Start-Job -ScriptBlock $StatusScript -ArgumentList $Root, $v.Commit, $NoFetch
}

$PrScript = {
    param([string]$Slug)
    $ErrorActionPreference = "Stop"
    [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
    $list = Invoke-RestMethod -Uri "https://api.github.com/repos/$Slug/pulls?state=open&per_page=60" `
        -Headers @{ "User-Agent" = "reyvec-launcher"; "Accept" = "application/vnd.github+json" } -TimeoutSec 20
    $out = @()
    foreach ($p in @($list)) {
        # Ветку из чужой копии репозитория update.bat не скачает: такие PR не показываем.
        if ($p.head.repo -and $p.head.repo.full_name -eq $p.base.repo.full_name) {
            $out += [pscustomobject]@{ Number = [int]$p.number; Title = "$($p.title)"; Branch = "$($p.head.ref)"; Url = "$($p.html_url)"; Draft = [bool]$p.draft }
        }
    }
    return $out
}

function Start-PrLoad {
    if ($script:PrJob) { return }
    $Ui.Prs.Items.Clear()
    [void]$Ui.Prs.Items.Add((New-PrItem $null "Загружаю открытые PR..."))
    $script:PrJob = Start-Job -ScriptBlock $PrScript -ArgumentList $RepoSlug
}

function New-PrItem($Pr, [string]$Text) {
    $item = New-Object System.Windows.Controls.ListBoxItem
    $item.Foreground = "#E6E8EE"
    $item.Padding = "6,5"
    $tb = New-Object System.Windows.Controls.TextBlock
    $tb.TextWrapping = "Wrap"
    if ($Pr) {
        $num = New-Object System.Windows.Documents.Run ("#" + $Pr.Number + "  ")
        $num.Foreground = "#8B93A5"
        $title = New-Object System.Windows.Documents.Run ($Pr.Title)
        $tb.Inlines.Add($num)
        $tb.Inlines.Add($title)
        if ($Pr.Draft) {
            $d = New-Object System.Windows.Documents.Run ("  (черновик)")
            $d.Foreground = "#8B93A5"
            $tb.Inlines.Add($d)
        }
        $item.Tag = $Pr
        $item.ToolTip = "Ветка: " + $Pr.Branch
    } else {
        $tb.Text = $Text
        $tb.Foreground = "#8B93A5"
        $item.IsEnabled = $false
    }
    $item.Content = $tb
    return $item
}

function Show-Prs($list, [string]$Problem) {
    $Ui.Prs.Items.Clear()
    if ($Problem) {
        [void]$Ui.Prs.Items.Add((New-PrItem $null "Не удалось загрузить список PR: $Problem"))
    } elseif (-not $list -or @($list).Count -eq 0) {
        [void]$Ui.Prs.Items.Add((New-PrItem $null "Открытых PR нет."))
    } else {
        foreach ($p in @($list) | Sort-Object Number -Descending) { [void]$Ui.Prs.Items.Add((New-PrItem $p "")) }
    }
    Refresh-Buttons
}

# --- Запуск батников ----------------------------------------------------------------------

function Start-Bat([string]$Bat, [string]$Arguments, [string]$Title) {
    $path = Join-Path $Root $Bat
    if (-not (Test-Path $path)) { Show-Error "Нет файла $Bat."; return $null }
    # cmd /c ""путь" параметры": внешние кавычки cmd снимает сам, путь может быть с пробелами.
    $line = "/c `"`"$path`" $Arguments`""
    $p = Start-Process -FilePath "cmd.exe" -ArgumentList $line -WorkingDirectory $Root -PassThru
    Set-Status ("Открыто: $Title ($Bat $Arguments)".Replace(" )", ")"))
    return $p
}

function Confirm-NothingRunning {
    $running = @(Get-Process -Name "reyvec-sandbox", "reyvec-editor", "isoclay", "reyvec-igra" -ErrorAction SilentlyContinue)
    if ($running.Count -eq 0) { return $true }
    $names = ($running | ForEach-Object { $_.ProcessName } | Sort-Object -Unique) -join ", "
    $answer = [System.Windows.MessageBox]::Show(
        "Сейчас открыто: $names.`nПока программа открыта, новая версия не сможет её заменить.`n`nЗакрой её и нажми «Да», или «Нет», чтобы не обновлять.",
        "Лаунчер ReyVec", "YesNo", "Warning")
    if ($answer -ne "Yes") { return $false }
    return (@(Get-Process -Name "reyvec-sandbox", "reyvec-editor", "isoclay", "reyvec-igra" -ErrorAction SilentlyContinue).Count -eq 0) -or
        ([System.Windows.MessageBox]::Show("Программа всё ещё открыта. Обновлять всё равно?", "Лаунчер ReyVec", "YesNo", "Warning") -eq "Yes")
}

function Start-Update([string]$Arguments, [string]$Title) {
    if (Test-UpdateRunning) { return }
    if (-not (Confirm-NothingRunning)) { return }
    $script:UpdateProcess = Start-Bat "update.bat" $Arguments $Title
    if ($script:UpdateProcess) {
        Set-Status "Идёт обновление: $Title. Окно обновления закроется по нажатию любой клавиши."
    }
    Refresh-Buttons
}

function Invoke-Special([string]$Kind) {
    switch ($Kind) {
        "dist" {
            New-Item -ItemType Directory -Force -Path $Dist | Out-Null
            Start-Process explorer.exe $Dist
        }
        "log" {
            $log = Join-Path $Dist "reyvec.log"
            if (Test-Path $log) { Start-Process notepad.exe $log } else { Show-Error "Журнала ещё нет: песочница ни разу не запускалась." }
        }
        "checks" { Start-Process "https://github.com/$RepoSlug/blob/main/docs/proverki-na-pk.md" }
        "shortcut" {
            $desktop = [Environment]::GetFolderPath("Desktop")
            $lnk = Join-Path $desktop "ReyVec.lnk"
            $shell = New-Object -ComObject WScript.Shell
            $s = $shell.CreateShortcut($lnk)
            $s.TargetPath = Join-Path $Root "launcher.bat"
            $s.WorkingDirectory = $Root
            $s.WindowStyle = 7
            $s.IconLocation = "$env:SystemRoot\System32\shell32.dll,12"
            $s.Description = "Лаунчер ReyVec"
            $s.Save()
            Set-Status "Ярлык «ReyVec» на рабочем столе готов."
        }
    }
}

# --- Кнопки групп -------------------------------------------------------------------------

function New-CardContent([string]$Title, [string]$Hint) {
    $sp = New-Object System.Windows.Controls.StackPanel
    $t = New-Object System.Windows.Controls.TextBlock
    $t.Text = $Title
    $t.FontWeight = "SemiBold"
    $h = New-Object System.Windows.Controls.TextBlock
    $h.Text = $Hint
    $h.FontSize = 11
    $h.Foreground = "#8B93A5"
    [void]$sp.Children.Add($t)
    [void]$sp.Children.Add($h)
    return $sp
}

$CardStyle = $Window.FindResource("Card")
$SectionStyle = $Window.FindResource("Section")
foreach ($g in $Groups) {
    $head = New-Object System.Windows.Controls.TextBlock
    $head.Style = $SectionStyle
    $head.Text = $g.Title
    [void]$Ui.Sections.Children.Add($head)
    $wrap = New-Object System.Windows.Controls.WrapPanel
    foreach ($a in $Actions | Where-Object { $_.Group -eq $g.Key }) {
        $b = New-Object System.Windows.Controls.Button
        $b.Style = $CardStyle
        $b.Content = New-CardContent $a.Title $a.Hint
        $b.Tag = $a
        if ($a.Bat) {
            $tip = ($a.Bat + " " + $a.Args).Trim()
            if ($a.Needs) { $tip += "`nНеактивна, пока нет dist\" + $a.Needs + " (сначала обнови) и пока идёт обновление." }
            $b.ToolTip = $tip
            if (-not (Test-Path (Join-Path $Root $a.Bat))) { throw "кнопка «$($a.Title)» ссылается на несуществующий $($a.Bat)" }
        }
        $b.Add_Click({
            param($sender, $e)
            try {
                $act = $sender.Tag
                if ($act.Special) { Invoke-Special $act.Special } else { [void](Start-Bat $act.Bat $act.Args $act.Title) }
            } catch { Show-Error $_.Exception.Message }
        })
        [void]$wrap.Children.Add($b)
        $script:ActionButtons += $b
    }
    [void]$Ui.Sections.Children.Add($wrap)
}

$Ui.UpdateMain.Add_Click({ try { Start-Update "" "обновление до main" } catch { Show-Error $_.Exception.Message } })
$Ui.Rebuild.Add_Click({ try { Start-Update "-NoPull" "пересборка без скачивания" } catch { Show-Error $_.Exception.Message } })
$Ui.BuildPr.Add_Click({
    try {
        $pr = $Ui.Prs.SelectedItem.Tag
        if ($pr) { Start-Update "-Branch $($pr.Branch)" "PR #$($pr.Number)" }
    } catch { Show-Error $_.Exception.Message }
})
$Ui.OpenPr.Add_Click({ try { $pr = $Ui.Prs.SelectedItem.Tag; if ($pr) { Start-Process $pr.Url } } catch { Show-Error $_.Exception.Message } })
$Ui.ReloadPrs.Add_Click({ try { Start-PrLoad } catch { Show-Error $_.Exception.Message } })
$Ui.Prs.Add_SelectionChanged({
    $Ui.OpenPr.IsEnabled = ($null -ne $Ui.Prs.SelectedItem)
    Refresh-Buttons
})

# --- Проверка без окна (CI) ---------------------------------------------------------------

Refresh-Built
Refresh-Buttons
if ($SelfTest) {
    $r = & $StatusScript $Root (Read-Version).Commit $true
    Show-News $r
    Show-Prs @([pscustomobject]@{ Number = 1; Title = "Проба"; Branch = "main"; Url = "https://github.com/$RepoSlug"; Draft = $true }) ""
    Write-Host "launcher self-test: $($script:ActionButtons.Count) buttons, repo $RepoSlug, built '$($Ui.Built.Text)'"
    Write-Host "news: $($Ui.News.Text)"
    exit 0
}

# --- Таймер: фоновые проверки и окно обновления --------------------------------------------

$timer = New-Object System.Windows.Threading.DispatcherTimer
$timer.Interval = [TimeSpan]::FromMilliseconds(500)
$script:WasUpdating = $false
$timer.Add_Tick({
    try {
        if ($script:StatusJob -and $script:StatusJob.State -ne "Running") {
            $r = Receive-Job $script:StatusJob -ErrorAction SilentlyContinue | Select-Object -Last 1
            Remove-Job $script:StatusJob -Force
            $script:StatusJob = $null
            Show-News $r
        }
        if ($script:PrJob -and $script:PrJob.State -ne "Running") {
            $err = ""
            if ($script:PrJob.State -eq "Failed") { $err = "$($script:PrJob.ChildJobs[0].JobStateInfo.Reason.Message)" }
            $list = Receive-Job $script:PrJob -ErrorAction SilentlyContinue
            Remove-Job $script:PrJob -Force
            $script:PrJob = $null
            if (-not $err -and $null -eq $list) { $list = @() }
            Show-Prs $list $err
        }
        $updating = Test-UpdateRunning
        if ($script:WasUpdating -and -not $updating) {
            $script:UpdateProcess = $null
            Refresh-Built
            Start-StatusCheck $true
            Set-Status "Обновление закончилось. Если были красные строки, пришли их Claude."
        }
        $script:WasUpdating = $updating
        Refresh-Buttons
    } catch { Write-Log "таймер: $($_.Exception.Message)" }
})

$Window.Add_ContentRendered({
    Start-StatusCheck $false
    Start-PrLoad
    $timer.Start()
})
$Window.Add_Closed({
    $timer.Stop()
    foreach ($j in @($script:StatusJob, $script:PrJob)) { if ($j) { Remove-Job $j -Force -ErrorAction SilentlyContinue } }
})

Write-Log "лаунчер открыт ($RepoSlug)"
try {
    [void]$Window.ShowDialog()
} catch {
    Show-Error $_.Exception.Message
    exit 1
}
exit 0

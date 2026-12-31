# Лаунчер ReyVec: одно окно вместо кучи батников.
# Слева разделы («Главное», «Проверить PR», «Мои ассеты», «Сцены 3D», …), справа строки-кнопки
# раздела; сверху — какая версия собрана, «Обновить до main» и поиск по всем кнопкам.
# Каждая кнопка открывает тот же батник, что и раньше, в своём окне консоли: батники остаются
# главным путём и работают без лаунчера.
#
# Запуск: двойной щелчок по launcher.bat в корне репозитория.
# Параметры:
#   -SelfTest          собрать окно и проверить кнопки, не показывая окно (проверка в CI).
#   -AssetsDir <папка> где искать сцены раздела «Мои ассеты» (по умолчанию
#                      Документы\ReyVec-assets-sceny).

param(
    [switch]$SelfTest,
    [string]$AssetsDir = ""
)

$ErrorActionPreference = "Stop"
$Root = Split-Path -Parent $PSScriptRoot
Set-Location $Root
$Dist = Join-Path $Root "dist"
$LogFile = Join-Path $Dist "launcher.log"
if (-not $AssetsDir) {
    $AssetsDir = Join-Path ([Environment]::GetFolderPath("MyDocuments")) "ReyVec-assets-sceny"
}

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

# --- Что умеет лаунчер: кнопки по разделам ------------------------------------------------
# Group — раздел (ключ из $Groups ниже; незнакомый ключ попадает в «Прочее»).
# Bat — батник от корня, Args — его параметры, Needs — имя программы в dist (только имя, без
# папки), без которой кнопка неактивна, Lock — кнопка запускает программу из dist (во время
# обновления нельзя). Hint — одна строка пояснения справа от названия.

$Actions = @(
    @{ Group = "run"; Title = "Песочница"; Hint = "Сцены движка, всё новое видно здесь"; Bat = "run.bat"; Args = ""; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "run"; Title = "Демо-игра"; Hint = "Платформер «Лес и мастерская» с меню"; Bat = "run.bat"; Args = "--project games\demo"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "run"; Title = "Демо-новелла"; Hint = "«Лесная тропа»: два пути, две концовки, язык в настройках"; Bat = "run.bat"; Args = "--project games\novella"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "run"; Title = "Витрина"; Hint = "Приложение из папки games\vitrina"; Bat = "run.bat"; Args = "--project games\vitrina"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "run"; Title = "Редактор"; Hint = "Редактор движка"; Bat = "tools\editor.bat"; Args = ""; Needs = "reyvec-editor.exe"; Lock = $true },
    @{ Group = "run"; Title = "IsoClay"; Hint = "Редактор 3D-моделей"; Bat = "tools\isoclay.bat"; Args = ""; Needs = "isoclay.exe"; Lock = $true },
    @{ Group = "run"; Title = "Разговоры с жителями"; Hint = "Диалоги в окне консоли"; Bat = "tools\rech.bat"; Args = ""; Needs = ""; Lock = $true },

    @{ Group = "scenes"; Title = "Герои: рыцарь"; Hint = "Рыцарем можно ходить (WASD), прыгать (пробел) и бить (F)"; Bat = "run.bat"; Args = "--space-file scenes\3d\geroi.rspace"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "scenes"; Title = "Подземелье: набор"; Hint = "Все детали набора подземелья рядами, пол, стена с дверью"; Bat = "run.bat"; Args = "--space-file scenes\3d\podzemelie.rspace"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "scenes"; Title = "Листья и материалы"; Hint = "Листья, рельеф, металл, свечение и стекло у моделей из файлов"; Bat = "run.bat"; Args = "--space-file scenes\3d\foliage.rspace"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "scenes"; Title = "Шкаф: четыре состояния"; Hint = "Один файл модели: закрыт, открыт, пустой, заполненный"; Bat = "run.bat"; Args = "--space-file scenes\3d\states.rspace"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "scenes"; Title = "Спрайты шкафа: 8 сторон"; Hint = "Каждый шкаф сцены состояний снят по кругу на прозрачном фоне: картинки в target\release\snapshots\спрайты\states, общий лист лист.png"; Bat = "run.bat"; Args = "--sprites scenes\3d\states.rspace 8"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "scenes"; Title = "Значки шкафов"; Hint = "Значок 128x128 каждого шкафа сцены состояний на три четверти: target\release\snapshots\значки\states"; Bat = "run.bat"; Args = "--icons scenes\3d\states.rspace"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "scenes"; Title = "Кисти мира: склад и пожар"; Hint = "Зоны заполнены кистями: склад новый и через 30 лет, след пожара"; Bat = "run.bat"; Args = "--space-file scenes\3d\brushes.rspace"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "scenes"; Title = "Карта цветами: склады по картинке"; Hint = "Зоны уровня из PNG: каждый цвет картинки - своя кисть"; Bat = "run.bat"; Args = "--space-file scenes\3d\brush-map.rspace"; Needs = "reyvec-sandbox.exe"; Lock = $true },

    @{ Group = "checks"; Title = "Проверить всё"; Hint = "Редактор и игра сами проходят шаги, 2 минуты"; Bat = "tools\proverit.bat"; Args = ""; Needs = "reyvec-editor.exe"; Lock = $true },
    @{ Group = "checks"; Title = "Проверить всё быстро"; Hint = "То же ровным шагом, игра без окна, во много раз быстрее"; Bat = "tools\proverit.bat"; Args = "-Fast -Hidden"; Needs = "reyvec-editor.exe"; Lock = $true },
    @{ Group = "checks"; Title = "Боты: пять привычек"; Hint = "Арена 20 раз каждым ботом, отчёт, где застревал"; Bat = "run.bat"; Args = "--bots scenes\vitrina\arena-1.rscene 20 all"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "checks"; Title = "Баланс оружия"; Hint = "Арена с каждым оружием 50 раз: какое лучше"; Bat = "run.bat"; Args = "--balance scenes\vitrina\arena-1.rscene 50"; Needs = "reyvec-sandbox.exe"; Lock = $true },

    @{ Group = "world"; Title = "Прогон экономики"; Hint = "Рынок демо на 100 дней: цены и нехватки"; Bat = "run.bat"; Args = "--economy games\demo 100"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "world"; Title = "Цепочки крафта"; Hint = "Рецепты демо деревом до сырья и где цепочка рвётся"; Bat = "run.bat"; Args = "--craft games\demo"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "world"; Title = "Уровни героя"; Hint = "Кривая опыта демо: шаги, награды, сколько чучел бить"; Bat = "run.bat"; Args = "--levels games\demo 5"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "world"; Title = "Сохранение игры"; Hint = "Сохранение демо таблицей: уровень, герой, вещи и память игры"; Bat = "run.bat"; Args = "--save games\demo"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "world"; Title = "Энциклопедия мира"; Hint = "Персонажи, места, вещи демо и где каждый упомянут"; Bat = "run.bat"; Args = "--lore games\demo"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "world"; Title = "Следы решений"; Hint = "Где каждый флаг сюжета демо ставится и где читается"; Bat = "run.bat"; Args = "--decisions games\demo"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "world"; Title = "Сутки мира"; Hint = "Распорядок кузнеца и Петьки по часам: кто где, кто с кем встречается"; Bat = "run.bat"; Args = "--timeline ."; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "world"; Title = "Разговор при разных решениях"; Hint = "Прощание мастера: ответ «вернусь» и «нет» рядом"; Bat = "run.bat"; Args = "--talk games\demo master.proshchanie vs pick=2"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "world"; Title = "200 жителей"; Hint = "Фабрика жителей: семьи, дома, работа по таблицам «Профессии» и «Имена»"; Bat = "run.bat"; Args = "--residents games\demo 200"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "world"; Title = "Город за месяц"; Hint = "200 жителей живут 30 дней без игрока: смены работы, переезды, ссоры, журнал"; Bat = "run.bat"; Args = "--town games\demo 30"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "world"; Title = "Сутки города"; Hint = "Где 200 жителей в каждый час: утром улицы полны, ночью пусто"; Bat = "run.bat"; Args = "--town-day games\demo"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "world"; Title = "Фракции за месяц"; Hint = "Банды и стража делят районы демо: карта до и после, журнал стычек"; Bat = "run.bat"; Args = "--factions games\demo 30"; Needs = "reyvec-sandbox.exe"; Lock = $true },

    @{ Group = "zamer"; Title = "2D на Radeon"; Hint = "Три сцены по 20 секунд"; Bat = "tools\zamer.bat"; Args = ""; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "zamer"; Title = "2D на RTX 5080"; Hint = "Три сцены по 20 секунд"; Bat = "tools\zamer.bat"; Args = "-Gpu 5080"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "zamer"; Title = "Демо на Radeon"; Hint = "Четыре уровня демо"; Bat = "tools\zamer.bat"; Args = "-Demo"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "zamer"; Title = "Демо на RTX 5080"; Hint = "Четыре уровня демо"; Bat = "tools\zamer.bat"; Args = "-Demo -Gpu 5080"; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "zamer"; Title = "3D на RTX 5080"; Hint = "Лучи и треугольники, 10 сцен, около 10 минут"; Bat = "tools\zamer-3d.bat"; Args = ""; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "zamer"; Title = "IsoClay на RTX 5080"; Hint = "Стенд моделей, 5–15 минут"; Bat = "tools\zamer-isoclay.bat"; Args = ""; Needs = "reyvec-sandbox.exe"; Lock = $true },
    @{ Group = "zamer"; Title = "IsoClay на Radeon"; Hint = "Стенд моделей, 5–15 минут"; Bat = "tools\zamer-isoclay.bat"; Args = "-Gpu radeon"; Needs = "reyvec-sandbox.exe"; Lock = $true },

    @{ Group = "misc"; Title = "Собрать игру в архив"; Hint = "Демо в zip для другого ПК"; Bat = "tools\sobrat-igru.bat"; Args = ""; Needs = ""; Lock = $true },
    @{ Group = "misc"; Title = "Собрать витрину в архив"; Hint = "Приложение games\vitrina в zip"; Bat = "tools\sobrat-igru.bat"; Args = "-Game games\vitrina -ExeName vitrina"; Needs = ""; Lock = $true },
    @{ Group = "misc"; Title = "Модели из Unreal"; Hint = "Выбрать проект, модели появятся в IsoClay"; Bat = "tools\unreal.bat"; Args = ""; Needs = ""; Lock = $true },
    @{ Group = "misc"; Title = "Папка dist"; Hint = "Собранные программы и журналы"; Special = "dist" },
    @{ Group = "misc"; Title = "Журнал песочницы"; Hint = "dist\reyvec.log — прислать, если упало"; Special = "log" },
    @{ Group = "misc"; Title = "Проверки на ПК"; Hint = "Список того, что ждёт проверки"; Special = "checks" },
    @{ Group = "misc"; Title = "Ярлык на рабочий стол"; Hint = "Открывать лаунчер оттуда"; Special = "shortcut" }
)

# Разделы слева, по порядку. Особые: «pr» — список открытых PR, «assets» — сцены из папки
# «Мои ассеты» на этом ПК (строятся при открытии лаунчера).
$Groups = @(
    @{ Key = "run"; Title = "Главное" },
    @{ Key = "pr"; Title = "Проверить PR" },
    @{ Key = "assets"; Title = "Мои ассеты" },
    @{ Key = "scenes"; Title = "Сцены 3D" },
    @{ Key = "checks"; Title = "Проверки" },
    @{ Key = "world"; Title = "Мир и сюжет" },
    @{ Key = "zamer"; Title = "Замеры" },
    @{ Key = "misc"; Title = "Сборка и прочее" }
)

# Понятные имена сцен из «Моих ассетов». Сцена, которой здесь нет, показывается по имени файла.
$AssetNames = @{
    "rasteniya"        = @("Лес растений", "Около 800 растений")
    "materialy"        = @("Материалы", "Стекло, металл, ткань, свечение")
    "predmety"         = @("Предметы", "Ящики, бочки и другие детальные предметы")
    "nabor-gorod"      = @("Набор: город", "Модульный набор города")
    "nabor-podzemelie" = @("Набор: подземелье", "Модульный набор подземелья")
    "geroi"            = @("Герои", "Рыцарем можно ходить, прыгать и бить")
    "bistro-exterior"  = @("Бистро: улица", "Улица у кафе")
    "bistro-interior"  = @("Бистро: кафе", "Кафе внутри")
}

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
        Title="ReyVec" Width="980" Height="660" MinWidth="720" MinHeight="460"
        WindowStartupLocation="CenterScreen" Background="#16181D"
        FontFamily="Segoe UI" FontSize="13" Foreground="#E6E8EE">
  <Window.Resources>
    <!-- Строка-кнопка раздела: название слева, пояснение серым справа. -->
    <Style x:Key="Row" TargetType="Button">
      <Setter Property="Foreground" Value="#E6E8EE"/>
      <Setter Property="Background" Value="Transparent"/>
      <Setter Property="Height" Value="32"/>
      <Setter Property="Margin" Value="0,0,0,2"/>
      <Setter Property="Cursor" Value="Hand"/>
      <Setter Property="HorizontalContentAlignment" Value="Stretch"/>
      <Setter Property="Template">
        <Setter.Value>
          <ControlTemplate TargetType="Button">
            <Border x:Name="b" Background="{TemplateBinding Background}" CornerRadius="6" Padding="10,0">
              <ContentPresenter VerticalAlignment="Center" HorizontalAlignment="Stretch"/>
            </Border>
            <ControlTemplate.Triggers>
              <Trigger Property="IsMouseOver" Value="True">
                <Setter TargetName="b" Property="Background" Value="#262B35"/>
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
    <!-- Небольшая кнопка сверху и под списком PR. -->
    <Style x:Key="Small" TargetType="Button">
      <Setter Property="Foreground" Value="#E6E8EE"/>
      <Setter Property="Background" Value="#242832"/>
      <Setter Property="BorderBrush" Value="#30353F"/>
      <Setter Property="Height" Value="30"/>
      <Setter Property="Margin" Value="0,0,8,0"/>
      <Setter Property="Cursor" Value="Hand"/>
      <Setter Property="Template">
        <Setter.Value>
          <ControlTemplate TargetType="Button">
            <Border x:Name="b" Background="{TemplateBinding Background}" BorderBrush="{TemplateBinding BorderBrush}"
                    BorderThickness="1" CornerRadius="6" Padding="12,0">
              <ContentPresenter VerticalAlignment="Center" HorizontalAlignment="Center"/>
            </Border>
            <ControlTemplate.Triggers>
              <Trigger Property="IsMouseOver" Value="True">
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
    <Style x:Key="Primary" TargetType="Button" BasedOn="{StaticResource Small}">
      <Setter Property="Background" Value="#2563EB"/>
      <Setter Property="BorderBrush" Value="#3B82F6"/>
      <Setter Property="Foreground" Value="White"/>
    </Style>
    <!-- Пункт раздела слева. -->
    <Style x:Key="Nav" TargetType="ListBoxItem">
      <Setter Property="Foreground" Value="#C9CFDB"/>
      <Setter Property="Height" Value="32"/>
      <Setter Property="Cursor" Value="Hand"/>
      <Setter Property="Template">
        <Setter.Value>
          <ControlTemplate TargetType="ListBoxItem">
            <Border x:Name="b" Background="Transparent" CornerRadius="6" Padding="12,0" Margin="0,0,0,2">
              <ContentPresenter VerticalAlignment="Center"/>
            </Border>
            <ControlTemplate.Triggers>
              <Trigger Property="IsMouseOver" Value="True">
                <Setter TargetName="b" Property="Background" Value="#22262F"/>
              </Trigger>
              <Trigger Property="IsSelected" Value="True">
                <Setter TargetName="b" Property="Background" Value="#2A3140"/>
                <Setter Property="Foreground" Value="White"/>
              </Trigger>
            </ControlTemplate.Triggers>
          </ControlTemplate>
        </Setter.Value>
      </Setter>
    </Style>
  </Window.Resources>

  <Grid>
    <Grid.RowDefinitions>
      <RowDefinition Height="Auto"/>
      <RowDefinition Height="*"/>
      <RowDefinition Height="Auto"/>
    </Grid.RowDefinitions>

    <!-- Шапка: версия, обновление, поиск. -->
    <Border Grid.Row="0" Background="#1B1E24" BorderBrush="#2A2E37" BorderThickness="0,0,0,1" Padding="18,12">
      <Grid>
        <Grid.ColumnDefinitions>
          <ColumnDefinition Width="*"/>
          <ColumnDefinition Width="Auto"/>
        </Grid.ColumnDefinitions>
        <StackPanel Grid.Column="0" VerticalAlignment="Center">
          <StackPanel Orientation="Horizontal">
            <TextBlock Text="ReyVec" FontSize="20" FontWeight="Bold" VerticalAlignment="Center"/>
            <TextBlock x:Name="Built" Margin="14,0,0,0" Foreground="#8B93A5" VerticalAlignment="Center" TextTrimming="CharacterEllipsis"/>
          </StackPanel>
          <TextBlock x:Name="News" Margin="0,3,0,0" Foreground="#A9B1C2" Text="Проверяю GitHub..." TextTrimming="CharacterEllipsis"/>
          <TextBlock x:Name="Warn" Margin="0,3,0,0" Foreground="#F5B041" Visibility="Collapsed" TextWrapping="Wrap"/>
        </StackPanel>
        <StackPanel Grid.Column="1" Orientation="Horizontal" VerticalAlignment="Center">
          <Button x:Name="UpdateMain" Style="{StaticResource Primary}" ToolTip="update.bat: скачать свежий код и собрать">
            <TextBlock Text="Обновить до main" FontWeight="SemiBold"/>
          </Button>
          <Button x:Name="Rebuild" Style="{StaticResource Small}" ToolTip="update.bat -NoPull: собрать то, что уже скачано" Margin="0">
            <TextBlock Text="Пересобрать"/>
          </Button>
        </StackPanel>
      </Grid>
    </Border>

    <Grid Grid.Row="1">
      <Grid.ColumnDefinitions>
        <ColumnDefinition Width="200"/>
        <ColumnDefinition Width="*"/>
      </Grid.ColumnDefinitions>
      <!-- Разделы и поиск. -->
      <DockPanel Grid.Column="0" Background="#1B1E24" Margin="0">
        <Border DockPanel.Dock="Top" Margin="10,12,10,8" Background="#242832" BorderBrush="#30353F" BorderThickness="1" CornerRadius="6">
          <Grid>
            <TextBlock x:Name="SearchHint" Text="Найти кнопку..." Foreground="#6B7385" Margin="9,6,0,0" IsHitTestVisible="False"/>
            <TextBox x:Name="Search" Background="Transparent" Foreground="#E6E8EE" CaretBrush="#E6E8EE"
                     BorderThickness="0" Padding="6,6" VerticalContentAlignment="Center"/>
          </Grid>
        </Border>
        <ListBox x:Name="Nav" Background="Transparent" BorderThickness="0" Margin="8,0,8,8"
                 ItemContainerStyle="{StaticResource Nav}" ScrollViewer.HorizontalScrollBarVisibility="Disabled"/>
      </DockPanel>
      <!-- Содержимое раздела. -->
      <ScrollViewer x:Name="PageScroll" Grid.Column="1" VerticalScrollBarVisibility="Auto" Padding="18,14,14,10">
        <StackPanel>
          <TextBlock x:Name="PageTitle" FontSize="16" FontWeight="SemiBold" Margin="10,0,0,10"/>
          <ContentControl x:Name="Page"/>
        </StackPanel>
      </ScrollViewer>
    </Grid>

    <Border Grid.Row="2" Background="#1B1E24" BorderBrush="#2A2E37" BorderThickness="0,1,0,0" Padding="18,6">
      <TextBlock x:Name="Status" Foreground="#8B93A5" Text="Готово" TextTrimming="CharacterEllipsis"/>
    </Border>
  </Grid>
</Window>
'@

$Window = [Windows.Markup.XamlReader]::Parse($Xaml)
$Ui = @{}
foreach ($name in @("Built", "News", "Warn", "UpdateMain", "Rebuild", "Search", "SearchHint", "Nav", "PageScroll", "PageTitle", "Page", "Status")) {
    $Ui[$name] = $Window.FindName($name)
    if ($null -eq $Ui[$name]) { throw "в окне нет элемента $name" }
}
[System.Windows.Controls.ToolTipService]::SetInitialShowDelay($Window, 0)
$RowStyle = $Window.FindResource("Row")
$SmallStyle = $Window.FindResource("Small")
$BrushConv = New-Object System.Windows.Media.BrushConverter
function Get-Brush([string]$Hex) { return $BrushConv.ConvertFromString($Hex) }

# --- Состояние ----------------------------------------------------------------------------

$script:UpdateProcess = $null   # окно обновления, пока оно открыто
$script:StatusJob = $null       # фоновая проверка «что нового в main»
$script:PrJob = $null           # фоновая загрузка списка PR
$script:ActionButtons = New-Object System.Collections.ArrayList   # строки всех разделов
$script:SearchButtons = New-Object System.Collections.ArrayList   # строки страницы поиска
$script:Pages = @{}             # раздел -> его страница
$script:NavItems = @{}          # раздел -> пункт слева
$script:AssetCount = 0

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
    foreach ($b in @($script:ActionButtons) + @($script:SearchButtons)) {
        $a = $b.Tag
        $ok = $true
        if ($a.Needs -and -not (Test-Path (Join-Path $Dist $a.Needs))) { $ok = $false }
        if ($a.Lock -and $busy) { $ok = $false }
        $b.IsEnabled = $ok
    }
    $Ui.UpdateMain.IsEnabled = -not $busy
    $Ui.Rebuild.IsEnabled = -not $busy
    if ($script:BuildPr) { $script:BuildPr.IsEnabled = (-not $busy) -and ($null -ne $script:PrList.SelectedItem) }
}

function Refresh-Built {
    $v = Read-Version
    if ($v.Commit) {
        $Ui.Built.Text = "собрано: $($v.Branch), $($v.Commit), $($v.Built)"
    } else {
        $Ui.Built.Text = "ещё ничего не собрано: нажми «Обновить до main»"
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
        $result.Titles = @(git log --format=%s -n 15 "$base..origin/main" 2>$null)
    } elseif ($result.Ok) {
        $result.Ok = $false
        $result.Error = "не удалось сравнить с main"
    }
    return [pscustomobject]$result
}

# Одна строка в шапке; весь список изменений — в подсказке и на странице «Главное».
function Show-News($r) {
    $script:NewsLines = @()
    if (-not $r) {
        $Ui.News.Text = "Не получилось узнать, что нового в main."
    } elseif ($r.Count -gt 0) {
        $Ui.News.Text = "В main новее на $($r.Count) изм. — нажми «Обновить до main». Наведи мышь, чтобы увидеть, что нового."
        $script:NewsLines = @($r.Titles)
        if ($r.Count -gt $r.Titles.Count) { $script:NewsLines += "…и ещё $($r.Count - $r.Titles.Count)" }
        $Ui.News.ToolTip = ($script:NewsLines | ForEach-Object { "•  $_" }) -join "`n"
    } elseif ($r.Ok) {
        $Ui.News.Text = "Собрана свежая версия, в main ничего нового."
        $Ui.News.ToolTip = $null
    } else {
        $Ui.News.Text = "Не получилось узнать, что нового в main: $($r.Error)."
        $Ui.News.ToolTip = $null
    }
    Show-NewsBox
}

function Show-NewsBox {
    if (-not $script:NewsBox) { return }
    if ($script:NewsLines -and @($script:NewsLines).Count -gt 0) {
        $script:NewsBox.Text = "Новое в main, ещё не собрано:`n" + (($script:NewsLines | ForEach-Object { "•  $_" }) -join "`n")
        $script:NewsBox.Visibility = "Visible"
    } else {
        $script:NewsBox.Visibility = "Collapsed"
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
    $script:PrList.Items.Clear()
    [void]$script:PrList.Items.Add((New-PrItem $null "Загружаю открытые PR..."))
    $script:PrJob = Start-Job -ScriptBlock $PrScript -ArgumentList $RepoSlug
}

function New-PrItem($Pr, [string]$Text) {
    $item = New-Object System.Windows.Controls.ListBoxItem
    $item.Foreground = Get-Brush "#E6E8EE"
    $item.Padding = New-Object System.Windows.Thickness(6, 4, 6, 4)
    $tb = New-Object System.Windows.Controls.TextBlock
    $tb.TextWrapping = "Wrap"
    if ($Pr) {
        $num = New-Object System.Windows.Documents.Run ("#" + $Pr.Number + "  ")
        $num.Foreground = Get-Brush "#8B93A5"
        $title = New-Object System.Windows.Documents.Run ($Pr.Title)
        $tb.Inlines.Add($num)
        $tb.Inlines.Add($title)
        if ($Pr.Draft) {
            $d = New-Object System.Windows.Documents.Run ("  (черновик)")
            $d.Foreground = Get-Brush "#8B93A5"
            $tb.Inlines.Add($d)
        }
        $item.Tag = $Pr
        $item.ToolTip = "Ветка: " + $Pr.Branch
    } else {
        $tb.Text = $Text
        $tb.Foreground = Get-Brush "#8B93A5"
        $item.IsEnabled = $false
    }
    $item.Content = $tb
    return $item
}

function Show-Prs($list, [string]$Problem) {
    $script:PrList.Items.Clear()
    $n = 0
    if ($Problem) {
        [void]$script:PrList.Items.Add((New-PrItem $null "Не удалось загрузить список PR: $Problem"))
    } elseif (-not $list -or @($list).Count -eq 0) {
        [void]$script:PrList.Items.Add((New-PrItem $null "Открытых PR нет."))
    } else {
        foreach ($p in @($list) | Sort-Object Number -Descending) { [void]$script:PrList.Items.Add((New-PrItem $p "")); $n++ }
    }
    Set-NavCount "pr" $n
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
    $names = @("reyvec-sandbox", "reyvec-editor", "isoclay", "reyvec-igra")
    $running = @(Get-Process -Name $names -ErrorAction SilentlyContinue)
    if ($running.Count -eq 0) { return $true }
    $list = ($running | ForEach-Object { $_.ProcessName } | Sort-Object -Unique) -join ", "
    $answer = [System.Windows.MessageBox]::Show(
        "Сейчас открыто: $list.`nПока программа открыта, новая версия не сможет её заменить.`n`nЗакрой её и нажми «Да», или «Нет», чтобы не обновлять.",
        "Лаунчер ReyVec", "YesNo", "Warning")
    if ($answer -ne "Yes") { return $false }
    return (@(Get-Process -Name $names -ErrorAction SilentlyContinue).Count -eq 0) -or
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
        "assets-folder" {
            if (Test-Path $AssetsDir) { Start-Process explorer.exe $AssetsDir } else { Show-Error "Папки $AssetsDir нет на этом ПК." }
        }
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

# --- Строки-кнопки ------------------------------------------------------------------------

function New-ActionRow($a) {
    $b = New-Object System.Windows.Controls.Button
    $b.Style = $RowStyle
    $g = New-Object System.Windows.Controls.Grid
    $c1 = New-Object System.Windows.Controls.ColumnDefinition
    $c1.Width = New-Object System.Windows.GridLength(250)
    $c2 = New-Object System.Windows.Controls.ColumnDefinition
    [void]$g.ColumnDefinitions.Add($c1)
    [void]$g.ColumnDefinitions.Add($c2)
    $t = New-Object System.Windows.Controls.TextBlock
    $t.Text = $a.Title
    $t.FontWeight = "SemiBold"
    $t.TextTrimming = "CharacterEllipsis"
    $t.VerticalAlignment = "Center"
    $h = New-Object System.Windows.Controls.TextBlock
    $h.Text = $a.Hint
    $h.Foreground = Get-Brush "#8B93A5"
    $h.TextTrimming = "CharacterEllipsis"
    $h.VerticalAlignment = "Center"
    [System.Windows.Controls.Grid]::SetColumn($h, 1)
    [void]$g.Children.Add($t)
    [void]$g.Children.Add($h)
    $b.Content = $g
    $b.Tag = $a
    $tip = $a.Title
    if ($a.Hint) { $tip += "`n" + $a.Hint }
    if ($a.Bat) {
        $tip += "`n`n" + ($a.Bat + " " + $a.Args).Trim()
        if ($a.Needs) { $tip += "`nСерая, пока нет dist\" + $a.Needs + " (сначала обнови) и пока идёт обновление." }
    }
    $b.ToolTip = $tip
    $b.Add_Click({
        param($sender, $e)
        try {
            $act = $sender.Tag
            if ($act.Special) { Invoke-Special $act.Special } else { [void](Start-Bat $act.Bat $act.Args $act.Title) }
        } catch { Show-Error $_.Exception.Message }
    })
    return $b
}

function New-Note([string]$Text) {
    $n = New-Object System.Windows.Controls.TextBlock
    $n.Text = $Text
    $n.Foreground = Get-Brush "#8B93A5"
    $n.TextWrapping = "Wrap"
    $n.Margin = New-Object System.Windows.Thickness(10, 0, 0, 10)
    return $n
}

function Test-Action($a) {
    if ($a.Bat -and -not (Test-Path (Join-Path $Root $a.Bat))) { throw "кнопка «$($a.Title)» ссылается на несуществующий $($a.Bat)" }
    if ($a.Needs -and ($a.Needs -match '[\\/]')) { throw "у кнопки «$($a.Title)» Needs должен быть именем программы в dist, без папки: $($a.Needs)" }
}

# Сцены из папки «Мои ассеты» (на этом ПК, не из репозитория).
function Get-AssetActions {
    $out = @()
    if (-not (Test-Path $AssetsDir)) { return $out }
    foreach ($f in Get-ChildItem -Path $AssetsDir -Filter "*.rspace" -File | Sort-Object Name) {
        $key = [System.IO.Path]::GetFileNameWithoutExtension($f.Name)
        $title = $key
        $hint = $f.Name
        if ($AssetNames.ContainsKey($key)) { $title = $AssetNames[$key][0]; $hint = $AssetNames[$key][1] }
        $mb = [math]::Round($f.Length / 1MB, 1)
        if ($mb -ge 1) { $hint += "  ·  $mb МБ" }
        $out += @{ Group = "assets"; Title = $title; Hint = $hint; Bat = "run.bat"; Args = "--space-file `"$($f.FullName)`""; Needs = "reyvec-sandbox.exe"; Lock = $true }
    }
    return $out
}

# --- Разделы ------------------------------------------------------------------------------

$known = @{}
foreach ($g in $Groups) { $known[$g.Key] = $true }
foreach ($a in $Actions) { if (-not $known.ContainsKey($a.Group)) { $a.Group = "misc" } }
$AssetActions = @(Get-AssetActions)
$script:AssetCount = $AssetActions.Count

function Set-NavCount([string]$Key, [int]$Count) {
    $item = $script:NavItems[$Key]
    if (-not $item) { return }
    $title = ($Groups | Where-Object { $_.Key -eq $Key }).Title
    $sp = New-Object System.Windows.Controls.DockPanel
    $c = New-Object System.Windows.Controls.TextBlock
    $c.Text = if ($Count -gt 0) { "$Count" } else { "" }
    $c.Foreground = Get-Brush "#6B7385"
    [System.Windows.Controls.DockPanel]::SetDock($c, "Right")
    $t = New-Object System.Windows.Controls.TextBlock
    $t.Text = $title
    [void]$sp.Children.Add($c)
    [void]$sp.Children.Add($t)
    $item.Content = $sp
}

foreach ($g in $Groups) {
    $page = New-Object System.Windows.Controls.StackPanel
    $rows = @()
    switch ($g.Key) {
        "pr" {
            [void]$page.Children.Add((New-Note "Открытые PR с GitHub. Выбери и нажми «Собрать выбранный PR» — это update.bat -Branch <ветка>. После проверки вернись на main кнопкой «Обновить до main» сверху."))
            $script:PrList = New-Object System.Windows.Controls.ListBox
            $script:PrList.Height = 330
            $script:PrList.Background = Get-Brush "#1D2027"
            $script:PrList.Foreground = Get-Brush "#E6E8EE"
            $script:PrList.BorderBrush = Get-Brush "#30353F"
            [System.Windows.Controls.ScrollViewer]::SetHorizontalScrollBarVisibility($script:PrList, "Disabled")
            [void]$page.Children.Add($script:PrList)
            $bar = New-Object System.Windows.Controls.StackPanel
            $bar.Orientation = "Horizontal"
            $bar.Margin = New-Object System.Windows.Thickness(0, 8, 0, 0)
            foreach ($spec in @(@("BuildPr", "Собрать выбранный PR"), @("OpenPr", "Открыть на GitHub"), @("ReloadPrs", "Обновить список"))) {
                $btn = New-Object System.Windows.Controls.Button
                $btn.Style = $SmallStyle
                $btn.Content = $spec[1]
                [void]$bar.Children.Add($btn)
                Set-Variable -Scope Script -Name $spec[0] -Value $btn
            }
            $script:BuildPr.IsEnabled = $false
            $script:OpenPr.IsEnabled = $false
            [void]$page.Children.Add($bar)
        }
        "assets" {
            if (Test-Path $AssetsDir) {
                [void]$page.Children.Add((New-Note "Сцены из папки $AssetsDir на этом ПК (их нет в репозитории). Новый файл .rspace в этой папке появится здесь при следующем открытии лаунчера."))
                if ($AssetActions.Count -eq 0) { [void]$page.Children.Add((New-Note "В папке пока нет ни одной сцены .rspace.")) }
            } else {
                [void]$page.Children.Add((New-Note "На этом ПК нет папки $AssetsDir. Положи туда сцены .rspace, и они появятся здесь кнопками."))
            }
            $rows = $AssetActions + @(@{ Group = "assets"; Title = "Открыть папку ассетов"; Hint = $AssetsDir; Special = "assets-folder" })
        }
        default { $rows = @($Actions | Where-Object { $_.Group -eq $g.Key }) }
    }
    if ($g.Key -eq "run") {
        $script:NewsBox = New-Note ""
        $script:NewsBox.Margin = New-Object System.Windows.Thickness(10, 14, 0, 0)
        $script:NewsBox.Visibility = "Collapsed"
    }
    foreach ($a in $rows) {
        Test-Action $a
        $b = New-ActionRow $a
        [void]$page.Children.Add($b)
        [void]$script:ActionButtons.Add($b)
    }
    if ($g.Key -eq "run") { [void]$page.Children.Add($script:NewsBox) }
    $script:Pages[$g.Key] = $page

    $item = New-Object System.Windows.Controls.ListBoxItem
    $item.Tag = $g.Key
    $script:NavItems[$g.Key] = $item
    [void]$Ui.Nav.Items.Add($item)
    $count = if ($g.Key -eq "assets") { $AssetActions.Count } else { @($rows).Count }
    Set-NavCount $g.Key $count
}

function Show-Page([string]$Key) {
    $g = $Groups | Where-Object { $_.Key -eq $Key }
    $Ui.PageTitle.Text = $g.Title
    $Ui.Page.Content = $script:Pages[$Key]
    $Ui.PageScroll.ScrollToTop()
}

# Поиск по названиям и пояснениям всех кнопок всех разделов.
function Show-Search([string]$Text) {
    $script:SearchButtons.Clear()
    $page = New-Object System.Windows.Controls.StackPanel
    $q = $Text.Trim().ToLowerInvariant()
    $found = 0
    foreach ($a in @($Actions) + @($AssetActions)) {
        if (("$($a.Title) $($a.Hint) $($a.Args)").ToLowerInvariant().Contains($q)) {
            $b = New-ActionRow $a
            [void]$page.Children.Add($b)
            [void]$script:SearchButtons.Add($b)
            $found++
        }
    }
    if ($found -eq 0) { [void]$page.Children.Add((New-Note "Ничего не нашлось.")) }
    $Ui.PageTitle.Text = "Найдено: $found"
    $Ui.Page.Content = $page
    $Ui.PageScroll.ScrollToTop()
    Refresh-Buttons
}

$Ui.Nav.Add_SelectionChanged({
    if ($Ui.Nav.SelectedItem) {
        if ($Ui.Search.Text) { $Ui.Search.Text = "" }
        Show-Page $Ui.Nav.SelectedItem.Tag
    }
})
$Ui.Search.Add_TextChanged({
    try {
        $Ui.SearchHint.Visibility = if ($Ui.Search.Text) { "Collapsed" } else { "Visible" }
        if ($Ui.Search.Text.Trim()) {
            $Ui.Nav.SelectedIndex = -1
            Show-Search $Ui.Search.Text
        } elseif ($Ui.Nav.SelectedIndex -lt 0) {
            $Ui.Nav.SelectedIndex = 0
        }
    } catch { Show-Error $_.Exception.Message }
})

$Ui.UpdateMain.Add_Click({ try { Start-Update "" "обновление до main" } catch { Show-Error $_.Exception.Message } })
$Ui.Rebuild.Add_Click({ try { Start-Update "-NoPull" "пересборка без скачивания" } catch { Show-Error $_.Exception.Message } })
$script:BuildPr.Add_Click({
    try {
        $pr = $script:PrList.SelectedItem.Tag
        if ($pr) { Start-Update "-Branch $($pr.Branch)" "PR #$($pr.Number)" }
    } catch { Show-Error $_.Exception.Message }
})
$script:OpenPr.Add_Click({ try { $pr = $script:PrList.SelectedItem.Tag; if ($pr) { Start-Process $pr.Url } } catch { Show-Error $_.Exception.Message } })
$script:ReloadPrs.Add_Click({ try { Start-PrLoad } catch { Show-Error $_.Exception.Message } })
$script:PrList.Add_SelectionChanged({
    $script:OpenPr.IsEnabled = ($null -ne $script:PrList.SelectedItem)
    Refresh-Buttons
})

$Ui.Nav.SelectedIndex = 0

# --- Проверка без окна (CI) ---------------------------------------------------------------

Refresh-Built
Refresh-Buttons
if ($SelfTest) {
    $r = & $StatusScript $Root (Read-Version).Commit $true
    Show-News $r
    Show-Prs @([pscustomobject]@{ Number = 1; Title = "Проба"; Branch = "main"; Url = "https://github.com/$RepoSlug"; Draft = $true }) ""
    foreach ($g in $Groups) { Show-Page $g.Key }
    Show-Search "демо"
    $hits = $script:SearchButtons.Count
    if ($hits -eq 0) { throw "поиск «демо» ничего не нашёл" }
    $files = @(Get-ChildItem -Path $AssetsDir -Filter "*.rspace" -File -ErrorAction SilentlyContinue).Count
    if ($script:AssetCount -ne $files) { throw "в «Моих ассетах» $($script:AssetCount) строк, а сцен в папке $files" }
    Write-Host "launcher self-test: $($script:ActionButtons.Count) rows in $($Groups.Count) sections, assets $($script:AssetCount), search hits $hits, repo $RepoSlug"
    Write-Host "built: $($Ui.Built.Text)"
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
    [void]$Ui.Search.Focus()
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

# Собирает установщик. Нужны Inno Setup 6.5+, Visual C++ Build Tools и папка dist (см. docs/build.md).
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
foreach ($f in 'ai1c.exe', 'rdp\ai1c_rdp.dll', 'rdp\ai1c-agent.exe', 'engine\llama-server.exe', 'bsl-language-server\bsl-language-server.exe') {
    if (-not (Test-Path "$root\dist\$f")) { throw "Нет файла dist\$f" }
}
# Компилятор пишет в программу пути сборки, а в них имя пользователя. Публиковать такую нельзя.
foreach ($f in 'ai1c.exe', 'rdp\ai1c_rdp.dll', 'rdp\ai1c-agent.exe') {
    if ([Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes("$root\dist\$f")).IndexOf($env:USERPROFILE, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
        throw "В $f есть путь к домашней папке. Соберите с --remap-path-prefix, см. docs/build.md"
    }
}
$iscc = @("$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw 'Не найден Inno Setup: winget install JRSoftware.InnoSetup' }
$crt = Get-ChildItem "$env:ProgramFiles\Microsoft Visual Studio\*\*\VC\Redist\MSVC\*\x64\*.CRT", "${env:ProgramFiles(x86)}\Microsoft Visual Studio\*\*\VC\Redist\MSVC\*\x64\*.CRT" -Directory -ErrorAction SilentlyContinue |
    Sort-Object { [version]$_.Parent.Parent.Name } | Select-Object -Last 1
if (-not $crt) { throw 'Не найдены библиотеки Visual C++ (VC\Redist)' }
# Пути внутри среды Java длинные, а Inno не открывает файлы дальше 260 знаков: собираем через короткую ссылку.
$link = Join-Path ([IO.Path]::GetTempPath()) "ai1c-$PID"
New-Item -ItemType Junction -Path $link -Target $root | Out-Null
try {
    & $iscc /Q "/DCrt=$($crt.FullName)" "$link\installer\ai1c.iss"
    if ($LASTEXITCODE) { throw "ISCC завершился с кодом $LASTEXITCODE" }
} finally {
    # Удаляет только ссылку, не папку проекта.
    [IO.Directory]::Delete($link)
}
Get-FileHash "$root\target\installer\ai1c-setup-*.exe" | Format-List Path, Hash

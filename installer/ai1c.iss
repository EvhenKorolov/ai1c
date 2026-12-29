; Установщик AI-помощника. Сборка: installer\build.ps1
; Программа, движок и проверка кода лежат внутри, модели скачиваются при установке.
#define AppExe "..\dist\ai1c.exe"
#define Ver GetVersionNumbersString(AppExe)
#define Ver Copy(Ver, 1, RPos(".", Ver) - 1)
; Для проверки установщика рядом с рабочей копией: /DId=... /DTitle=... (своё имя, чтобы не задеть ярлыки)
#ifndef Id
  #define Id "{{6E0B0C0B-5C52-4B0B-9B0E-A11C5E7D0831}"
#endif
#ifndef Title
  #define Title "AI-помощник 1С"
#endif
#ifndef Crt
  #error Запускайте installer\build.ps1
#endif
#define Chat "qwen2.5-coder-7b-instruct-q4_k_m.gguf"
#define ChatSize "4683073536"
#define ChatHash "509287f78cb4d4cf6b3843734733b914b2c158e43e22a7f4bf5e963800894d3c"
#define ChatUrl "https://huggingface.co/Qwen/Qwen2.5-Coder-7B-Instruct-GGUF/resolve/13fb94bfda8c8cf22497dc57b78f391a9acb426a/"
#define Fim "qwen2.5-coder-1.5b-instruct-q4_k_m.gguf"
#define FimSize "1117320768"
#define FimHash "cc324af070c2ecbfd324a30884d2f951a7ff756aba85cb811a6ec436933bb046"
#define FimUrl "https://huggingface.co/Qwen/Qwen2.5-Coder-1.5B-Instruct-GGUF/resolve/f86cb2c1fa58255f8052cc32aeede1b7482d4361/"

[Setup]
AppId={#Id}
AppName={#Title}
AppVersion={#Ver}
AppPublisher=EvhenKorolov
AppPublisherURL=https://github.com/EvhenKorolov/ai1c
VersionInfoVersion={#Ver}
DefaultDirName={autopf}\ai1c
DisableProgramGroupPage=yes
DisableDirPage=no
DisableWelcomePage=no
; Права администратора не нужны: ставим для текущего пользователя.
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
WizardStyle=modern dynamic
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\ai1c.exe
OutputDir=..\target\installer
OutputBaseFilename=ai1c-setup-{#Ver}
Compression=lzma2/max
SolidCompression=yes
CloseApplications=force

[Languages]
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"

[Messages]
ru.WelcomeLabel2=Установщик поставит AI-помощника для Конфигуратора 1С 8.3 и всё нужное для работы: движок, проверку кода и две модели.%n%nМодели скачаются из интернета, это 5,8 ГБ. Если файлы моделей уже есть, положите их в папку models рядом с установщиком, и загрузка не понадобится.

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"
Name: "startup"; Description: "Запускать при входе в Windows"; Flags: unchecked

[Files]
Source: "..\dist\ai1c.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "licenses\*"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "..\dist\engine\*"; DestDir: "{app}\engine"; Flags: ignoreversion recursesubdirs
; Библиотеки Visual C++ нужны движку, на чистой Windows их нет.
Source: "{#Crt}\msvcp140.dll"; DestDir: "{app}\engine"; Flags: ignoreversion
Source: "{#Crt}\vcruntime140.dll"; DestDir: "{app}\engine"; Flags: ignoreversion
Source: "{#Crt}\vcruntime140_1.dll"; DestDir: "{app}\engine"; Flags: ignoreversion
Source: "..\dist\bsl-language-server\*"; DestDir: "{app}\bsl-language-server"; Flags: ignoreversion recursesubdirs createallsubdirs
; Модели: сначала ищем рядом с установщиком, иначе скачиваем. Уже установленные не трогаем.
Source: "{src}\models\{#Fim}"; DestDir: "{app}\models"; Hash: "{#FimHash}"; ExternalSize: {#FimSize}; Flags: external ignoreversion; Check: Need('{#Fim}', '{#FimSize}') and Local('{#Fim}')
Source: "{#FimUrl}{#Fim}"; DestDir: "{app}\models"; DestName: "{#Fim}"; Hash: "{#FimHash}"; ExternalSize: {#FimSize}; Flags: external download ignoreversion; Check: Need('{#Fim}', '{#FimSize}') and not Local('{#Fim}')
Source: "{src}\models\{#Chat}"; DestDir: "{app}\models"; Hash: "{#ChatHash}"; ExternalSize: {#ChatSize}; Flags: external ignoreversion; Check: Need('{#Chat}', '{#ChatSize}') and Local('{#Chat}')
Source: "{#ChatUrl}{#Chat}"; DestDir: "{app}\models"; DestName: "{#Chat}"; Hash: "{#ChatHash}"; ExternalSize: {#ChatSize}; Flags: external download ignoreversion; Check: Need('{#Chat}', '{#ChatSize}') and not Local('{#Chat}')

[Icons]
Name: "{autoprograms}\{#Title}"; Filename: "{app}\ai1c.exe"
Name: "{autodesktop}\{#Title}"; Filename: "{app}\ai1c.exe"; Tasks: desktopicon
Name: "{autostartup}\{#Title}"; Filename: "{app}\ai1c.exe"; Tasks: startup

[Run]
Filename: "{app}\ai1c.exe"; Description: "{cm:LaunchProgram,AI-помощник 1С}"; Flags: nowait postinstall skipifsilent
; Тихое обновление из самой программы: вернуть панель, если её закрыли ради него.
Filename: "{app}\ai1c.exe"; Flags: nowait skipifnotsilent; Check: Param('relaunch')

[Code]
function Param(Name: String): Boolean;
begin
  Result := ExpandConstant('{param:' + Name + '|0}') = '1';
end;

function Local(Name: String): Boolean;
begin
  Result := FileExists(ExpandConstant('{src}\models\') + Name);
end;

// Модель нужна, если её нет или файл неполный. При обновлении модели не трогаем:
// человек мог удалить лишнюю сам.
function Need(Name, Size: String): Boolean;
var
  Have: Int64;
begin
  Result := not Param('update') and not (FileSize64(ExpandConstant('{app}\models\') + Name, Have) and (Have = StrToInt64(Size)));
end;

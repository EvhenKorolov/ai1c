; Установщик ИИшницы 1С. Сборка: installer\build.ps1
; Программа, движок и проверка кода лежат внутри, модели скачиваются при установке.
#define AppExe "..\dist\ai1c.exe"
#define Ver GetVersionNumbersString(AppExe)
#define Ver Copy(Ver, 1, RPos(".", Ver) - 1)
; Для проверки установщика рядом с рабочей копией: /DId=... /DTitle=... (своё имя, чтобы не задеть ярлыки)
#ifndef Id
  #define Id "{{6E0B0C0B-5C52-4B0B-9B0E-A11C5E7D0831}"
#endif
#ifndef Title
  #define Title "ИИшница 1С"
#endif
#ifndef Crt
  #error Запускайте installer\build.ps1
#endif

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
; Права администратора не нужны. На сервере можно поставить сразу для всех пользователей.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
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
; Windows помнит старые значки. По этой просьбе проводник перечитает их сразу после установки.
ChangesAssociations=yes

[Languages]
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"

[Messages]
ru.WelcomeLabel2=Установщик поставит ИИшницу 1С, AI-помощника для Конфигуратора 8.3, и всё нужное для работы: движок и проверку кода.%n%nОн оценит этот компьютер и предложит модели, которые на нём будут работать. Модели скачаются из интернета. Если файлы моделей уже есть, положите их в папку models рядом с установщиком, и загрузка не понадобится.

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"
Name: "auto"; Description: "Открывать помощника вместе с конфигуратором 1С"
Name: "startup"; Description: "Запускать при входе в Windows"; Flags: unchecked

[InstallDelete]
; До версии 0.7.0 программа называлась иначе.
Type: files; Name: "{autoprograms}\AI-помощник 1С.lnk"
Type: files; Name: "{autodesktop}\AI-помощник 1С.lnk"; Tasks: desktopicon
Type: files; Name: "{autostartup}\AI-помощник 1С.lnk"; Tasks: startup

[Files]
Source: "..\dist\ai1c.exe"; DestDir: "{app}"; Flags: ignoreversion
; Имя файла меняем вместе с рисунком: ярлык с новым именем значка не покажет старый из кэша.
Source: "..\assets\icon.ico"; DestDir: "{app}"; DestName: "ai1c-pan.ico"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
; Работа с Конфигуратором на сервере: модуль для клиента RDP и агент, который копируют на сервер.
Source: "..\dist\rdp\*"; DestDir: "{app}\rdp"; Flags: ignoreversion
Source: "licenses\*"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "..\dist\engine\*"; DestDir: "{app}\engine"; Flags: ignoreversion recursesubdirs
; Библиотеки Visual C++ нужны движку, на чистой Windows их нет.
Source: "{#Crt}\msvcp140.dll"; DestDir: "{app}\engine"; Flags: ignoreversion
Source: "{#Crt}\vcruntime140.dll"; DestDir: "{app}\engine"; Flags: ignoreversion
Source: "{#Crt}\vcruntime140_1.dll"; DestDir: "{app}\engine"; Flags: ignoreversion
Source: "..\dist\bsl-language-server\*"; DestDir: "{app}\bsl-language-server"; Flags: ignoreversion recursesubdirs createallsubdirs
; Модели те же, что в src/hw.rs, это сверяет тест. Сначала ищем рядом с установщиком, иначе скачиваем.
Source: "{src}\models\qwen2.5-coder-0.5b-instruct-q4_k_m.gguf"; DestDir: "{app}\models"; Hash: "1d9614638d18024d0fbb36575a15f1302a3adf044df10345688ec4f6e1c4ff32"; ExternalSize: 491400064; Flags: external ignoreversion; Check: Need('qwen2.5-coder-0.5b-instruct-q4_k_m.gguf', '491400064') and Local('qwen2.5-coder-0.5b-instruct-q4_k_m.gguf')
Source: "https://huggingface.co/Qwen/Qwen2.5-Coder-0.5B-Instruct-GGUF/resolve/ebb2015119c907b064c512bf053e945850b5875f/qwen2.5-coder-0.5b-instruct-q4_k_m.gguf"; DestDir: "{app}\models"; DestName: "qwen2.5-coder-0.5b-instruct-q4_k_m.gguf"; Hash: "1d9614638d18024d0fbb36575a15f1302a3adf044df10345688ec4f6e1c4ff32"; ExternalSize: 491400064; Flags: external download ignoreversion; Check: Need('qwen2.5-coder-0.5b-instruct-q4_k_m.gguf', '491400064') and not Local('qwen2.5-coder-0.5b-instruct-q4_k_m.gguf')
Source: "{src}\models\qwen2.5-coder-1.5b-instruct-q4_k_m.gguf"; DestDir: "{app}\models"; Hash: "cc324af070c2ecbfd324a30884d2f951a7ff756aba85cb811a6ec436933bb046"; ExternalSize: 1117320768; Flags: external ignoreversion; Check: Need('qwen2.5-coder-1.5b-instruct-q4_k_m.gguf', '1117320768') and Local('qwen2.5-coder-1.5b-instruct-q4_k_m.gguf')
Source: "https://huggingface.co/Qwen/Qwen2.5-Coder-1.5B-Instruct-GGUF/resolve/f86cb2c1fa58255f8052cc32aeede1b7482d4361/qwen2.5-coder-1.5b-instruct-q4_k_m.gguf"; DestDir: "{app}\models"; DestName: "qwen2.5-coder-1.5b-instruct-q4_k_m.gguf"; Hash: "cc324af070c2ecbfd324a30884d2f951a7ff756aba85cb811a6ec436933bb046"; ExternalSize: 1117320768; Flags: external download ignoreversion; Check: Need('qwen2.5-coder-1.5b-instruct-q4_k_m.gguf', '1117320768') and not Local('qwen2.5-coder-1.5b-instruct-q4_k_m.gguf')
Source: "{src}\models\qwen2.5-coder-7b-instruct-q4_k_m.gguf"; DestDir: "{app}\models"; Hash: "509287f78cb4d4cf6b3843734733b914b2c158e43e22a7f4bf5e963800894d3c"; ExternalSize: 4683073536; Flags: external ignoreversion; Check: Need('qwen2.5-coder-7b-instruct-q4_k_m.gguf', '4683073536') and Local('qwen2.5-coder-7b-instruct-q4_k_m.gguf')
Source: "https://huggingface.co/Qwen/Qwen2.5-Coder-7B-Instruct-GGUF/resolve/13fb94bfda8c8cf22497dc57b78f391a9acb426a/qwen2.5-coder-7b-instruct-q4_k_m.gguf"; DestDir: "{app}\models"; DestName: "qwen2.5-coder-7b-instruct-q4_k_m.gguf"; Hash: "509287f78cb4d4cf6b3843734733b914b2c158e43e22a7f4bf5e963800894d3c"; ExternalSize: 4683073536; Flags: external download ignoreversion; Check: Need('qwen2.5-coder-7b-instruct-q4_k_m.gguf', '4683073536') and not Local('qwen2.5-coder-7b-instruct-q4_k_m.gguf')
Source: "{src}\models\qwen2.5-coder-14b-instruct-q4_k_m.gguf"; DestDir: "{app}\models"; Hash: "c1e659736d89ac1065fb495330fb824d94001974a4bfa78e7270e43476a8d940"; ExternalSize: 8988110272; Flags: external ignoreversion; Check: Need('qwen2.5-coder-14b-instruct-q4_k_m.gguf', '8988110272') and Local('qwen2.5-coder-14b-instruct-q4_k_m.gguf')
Source: "https://huggingface.co/Qwen/Qwen2.5-Coder-14B-Instruct-GGUF/resolve/d0a692ef765eefbf2fabb130b3cb2e8917e3d225/qwen2.5-coder-14b-instruct-q4_k_m.gguf"; DestDir: "{app}\models"; DestName: "qwen2.5-coder-14b-instruct-q4_k_m.gguf"; Hash: "c1e659736d89ac1065fb495330fb824d94001974a4bfa78e7270e43476a8d940"; ExternalSize: 8988110272; Flags: external download ignoreversion; Check: Need('qwen2.5-coder-14b-instruct-q4_k_m.gguf', '8988110272') and not Local('qwen2.5-coder-14b-instruct-q4_k_m.gguf')
Source: "{src}\models\qwen2.5-coder-32b-instruct-q4_k_m.gguf"; DestDir: "{app}\models"; Hash: "4d64b316b5e6319d9613e0d97935d9ebd631fc7e334da400d00085eca749d085"; ExternalSize: 19851335872; Flags: external ignoreversion; Check: Need('qwen2.5-coder-32b-instruct-q4_k_m.gguf', '19851335872') and Local('qwen2.5-coder-32b-instruct-q4_k_m.gguf')
Source: "https://huggingface.co/Qwen/Qwen2.5-Coder-32B-Instruct-GGUF/resolve/9d3053fce650fe1cdbdb75998c2a87add9d178ef/qwen2.5-coder-32b-instruct-q4_k_m.gguf"; DestDir: "{app}\models"; DestName: "qwen2.5-coder-32b-instruct-q4_k_m.gguf"; Hash: "4d64b316b5e6319d9613e0d97935d9ebd631fc7e334da400d00085eca749d085"; ExternalSize: 19851335872; Flags: external download ignoreversion; Check: Need('qwen2.5-coder-32b-instruct-q4_k_m.gguf', '19851335872') and not Local('qwen2.5-coder-32b-instruct-q4_k_m.gguf')
Source: "{src}\models\Qwen3-Coder-30B-A3B-Instruct-Q4_K_M.gguf"; DestDir: "{app}\models"; Hash: "fadc3e5f8d42bf7e894a785b05082e47daee4df26680389817e2093056f088ad"; ExternalSize: 18556689568; Flags: external ignoreversion; Check: Need('Qwen3-Coder-30B-A3B-Instruct-Q4_K_M.gguf', '18556689568') and Local('Qwen3-Coder-30B-A3B-Instruct-Q4_K_M.gguf')
Source: "https://huggingface.co/unsloth/Qwen3-Coder-30B-A3B-Instruct-GGUF/resolve/b17cb02dd882d5b6ab62fc777ad2995f19668350/Qwen3-Coder-30B-A3B-Instruct-Q4_K_M.gguf"; DestDir: "{app}\models"; DestName: "Qwen3-Coder-30B-A3B-Instruct-Q4_K_M.gguf"; Hash: "fadc3e5f8d42bf7e894a785b05082e47daee4df26680389817e2093056f088ad"; ExternalSize: 18556689568; Flags: external download ignoreversion; Check: Need('Qwen3-Coder-30B-A3B-Instruct-Q4_K_M.gguf', '18556689568') and not Local('Qwen3-Coder-30B-A3B-Instruct-Q4_K_M.gguf')

[Icons]
Name: "{autoprograms}\{#Title}"; Filename: "{app}\ai1c.exe"; IconFilename: "{app}\ai1c-pan.ico"
Name: "{autodesktop}\{#Title}"; Filename: "{app}\ai1c.exe"; IconFilename: "{app}\ai1c-pan.ico"; Tasks: desktopicon
Name: "{autostartup}\{#Title}"; Filename: "{app}\ai1c.exe"; IconFilename: "{app}\ai1c-pan.ico"; Tasks: startup

[Registry]
; Обновление из программы не возвращает автозапуск, если человек выключил его в настройках.
Root: HKA; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "ai1c"; ValueData: """{app}\ai1c.exe"" --watch"; Flags: uninsdeletevalue; Tasks: auto; Check: MayAuto

[UninstallDelete]
Type: files; Name: "{app}\models\chosen.ini"
Type: files; Name: "{app}\models\*.part"

[Run]
Filename: "{app}\ai1c.exe"; Parameters: "--watch"; Flags: nowait runasoriginaluser; Check: HasAuto
Filename: "{app}\ai1c.exe"; Description: "{cm:LaunchProgram,ИИшница 1С}"; Flags: nowait postinstall skipifsilent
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

const
  Watch = 'Software\Microsoft\Windows\CurrentVersion\Run';
  Runtime = 'SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';

function OpenEvent(Access: DWORD; Inherit: BOOL; Name: String): THandle; external 'OpenEventW@kernel32.dll stdcall';
function SetEvent(H: THandle): BOOL; external 'SetEvent@kernel32.dll stdcall';
function CloseHandle(H: THandle): BOOL; external 'CloseHandle@kernel32.dll stdcall';

var
  Page: TWizardPage;
  Chat, Fim: TNewComboBox;
  Total: TNewStaticText;
  Report: String;
  ChatFiles, FimFiles: TStringList;

function HasAuto: Boolean;
begin
  Result := RegValueExists(HKCU, Watch, 'ai1c') or RegValueExists(HKLM, Watch, 'ai1c');
end;

function MayAuto: Boolean;
begin
  Result := not Param('update') or HasAuto;
end;

// Наблюдатель держит файл программы. Просим его закончить, новый запустится в конце.
procedure StopWatch;
var
  H: THandle;
begin
  H := OpenEvent(2, False, 'Local\ai1c-watch-stop');
  if H <> 0 then begin
    SetEvent(H);
    CloseHandle(H);
    Sleep(500);
  end;
end;

function Chosen(Box: TNewComboBox; Files: TStringList): String;
begin
  Result := '';
  if (Box <> nil) and (Box.ItemIndex >= 0) and (Box.ItemIndex < Files.Count) then
    Result := Files[Box.ItemIndex];
end;

// Модель нужна, если её выбрали и её нет или файл неполный.
// При обновлении модели не трогаем: человек мог удалить лишнюю сам.
function Need(Name, Size: String): Boolean;
var
  Have: Int64;
begin
  Result := not Param('update') and ((Chosen(Chat, ChatFiles) = Name) or (Chosen(Fim, FimFiles) = Name))
    and not (FileSize64(ExpandConstant('{app}\models\') + Name, Have) and (Have = StrToInt64(Size)));
end;

procedure Add(Box: TNewComboBox; Files: TStringList; Name, Best, Fallback: String);
begin
  Files.Add(Name);
  Box.Items.Add(GetIniString(Name, 'text', Name, Report));
  if (Best = Name) or (Best = '') and (Fallback = Name) then begin
    Box.ItemIndex := Files.Count - 1;
    Box.Items[Files.Count - 1] := Box.Items[Files.Count - 1] + ' (лучший выбор)';
    Box.ItemIndex := Files.Count - 1;
  end;
end;

function Text(Top, Height: Integer; Caption: String): TNewStaticText;
begin
  Result := TNewStaticText.Create(Page);
  Result.Parent := Page.Surface;
  Result.AutoSize := False;
  Result.WordWrap := True;
  Result.SetBounds(0, ScaleY(Top), Page.SurfaceWidth, ScaleY(Height));
  Result.Caption := Caption;
end;

function Box(Top: Integer): TNewComboBox;
begin
  Result := TNewComboBox.Create(Page);
  Result.Parent := Page.Surface;
  Result.Style := csDropDownList;
  Result.SetBounds(0, ScaleY(Top), Page.SurfaceWidth, ScaleY(23));
end;

procedure InitializeWizard;
var
  Code, I: Integer;
  Line, About: String;
begin
  ChatFiles := TStringList.Create;
  FimFiles := TStringList.Create;
  if Param('update') then
    Exit;
  // Оценку делает сама программа: в настройках она та же.
  Report := ExpandConstant('{tmp}\pc.ini');
  try
    ExtractTemporaryFile('ai1c.exe');
    Exec(ExpandConstant('{tmp}\ai1c.exe'), '--assess "' + Report + '" "' + ExpandConstant('{autopf}') + '"', '', SW_HIDE, ewWaitUntilTerminated, Code);
  except
    Log('Оценка компьютера не удалась: ' + GetExceptionMessage);
  end;
  About := '';
  for I := 0 to 4 do begin
    Line := GetIniString('pc', 'line' + IntToStr(I), '', Report);
    if Line <> '' then
      About := About + Line + #13#10;
  end;
  if About = '' then
    About := 'Оценить компьютер не получилось. Отмечен выбор для 16 ГБ памяти.';
  Page := CreateCustomPage(wpSelectDir, 'Модели для этого компьютера', 'Отмечены те, что лучше всего подходят. Поменять можно и потом в настройках.');
  Text(0, 92, About);
  Text(100, 16, 'Отвечает на вопросы и правит код:');
  Chat := Box(118);
  Text(152, 16, 'Дополняет код, пока вы пишете:');
  Fim := Box(170);
  Total := Text(204, 34, 'Скачивается один раз. Код вашей конфигурации при работе с этими моделями никуда не отправляется.');
  Add(Chat, ChatFiles, 'qwen2.5-coder-1.5b-instruct-q4_k_m.gguf', GetIniString('best', 'chat', '', Report), 'qwen2.5-coder-7b-instruct-q4_k_m.gguf');
  Add(Chat, ChatFiles, 'qwen2.5-coder-7b-instruct-q4_k_m.gguf', GetIniString('best', 'chat', '', Report), 'qwen2.5-coder-7b-instruct-q4_k_m.gguf');
  Add(Chat, ChatFiles, 'qwen2.5-coder-14b-instruct-q4_k_m.gguf', GetIniString('best', 'chat', '', Report), 'qwen2.5-coder-7b-instruct-q4_k_m.gguf');
  Add(Chat, ChatFiles, 'qwen2.5-coder-32b-instruct-q4_k_m.gguf', GetIniString('best', 'chat', '', Report), 'qwen2.5-coder-7b-instruct-q4_k_m.gguf');
  Add(Chat, ChatFiles, 'Qwen3-Coder-30B-A3B-Instruct-Q4_K_M.gguf', GetIniString('best', 'chat', '', Report), 'qwen2.5-coder-7b-instruct-q4_k_m.gguf');
  Add(Fim, FimFiles, 'qwen2.5-coder-0.5b-instruct-q4_k_m.gguf', GetIniString('best', 'fim', '', Report), 'qwen2.5-coder-1.5b-instruct-q4_k_m.gguf');
  Add(Fim, FimFiles, 'qwen2.5-coder-1.5b-instruct-q4_k_m.gguf', GetIniString('best', 'fim', '', Report), 'qwen2.5-coder-1.5b-instruct-q4_k_m.gguf');
  Add(Fim, FimFiles, 'qwen2.5-coder-7b-instruct-q4_k_m.gguf', GetIniString('best', 'fim', '', Report), 'qwen2.5-coder-1.5b-instruct-q4_k_m.gguf');
  Chat.Items.Add('Не скачивать, выберу потом в настройках');
  Fim.Items.Add('Не скачивать, выберу потом в настройках');
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  StopWatch;
  Result := '';
end;

function HasRuntime: Boolean;
var
  V: String;
begin
  Result := (RegQueryStringValue(HKLM32, Runtime, 'pv', V) or RegQueryStringValue(HKCU, Runtime, 'pv', V)) and (V <> '') and (V <> '0.0.0.0');
end;

// Редактор кода рисует WebView2. В Windows 11 он есть, на сервере его часто нет.
procedure AddRuntime;
var
  Code: Integer;
  Exe: String;
begin
  if HasRuntime then
    Exit;
  try
    DownloadTemporaryFile('https://go.microsoft.com/fwlink/p/?LinkId=2124703', 'webview2.exe', '', nil);
    Exe := ExpandConstant('{tmp}\webview2.exe');
    // Запускаем, только если файл подписан Microsoft.
    if Exec('powershell.exe', '-NoProfile -ExecutionPolicy Bypass -Command "$s = Get-AuthenticodeSignature -LiteralPath ''' + Exe + '''; if ($s.Status -ne ''Valid'' -or $s.SignerCertificate.Subject -notmatch ''O=Microsoft Corporation'') { exit 1 }"', '', SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0) then
      Exec(Exe, '/silent /install', '', SW_HIDE, ewWaitUntilTerminated, Code)
    else
      Log('Подпись WebView2 не подтверждена');
  except
    // Без него помощник работает в простом окне, без редактора кода.
    Log('WebView2 не установлен: ' + GetExceptionMessage);
  end;
end;

procedure CurStepChanged(Step: TSetupStep);
var
  S: String;
begin
  if Step <> ssPostInstall then
    Exit;
  AddRuntime;
  if Param('update') then
    Exit;
  S := 'chat=' + Chosen(Chat, ChatFiles) + #13#10 + 'fim=' + Chosen(Fim, FimFiles) + #13#10;
  ForceDirectories(ExpandConstant('{app}\models'));
  SaveStringToFile(ExpandConstant('{app}\models\chosen.ini'), S, False);
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if Step = usUninstall then begin
    StopWatch;
    RegDeleteValue(HKCU, Watch, 'ai1c');
    // Иначе клиент RDP искал бы удалённый модуль при каждом подключении.
    RegDeleteKeyIncludingSubkeys(HKCU, 'Software\Microsoft\Terminal Server Client\Default\AddIns\ai1c');
    DelTree(ExpandConstant('{localappdata}\ai1c\rdp'), True, True, True);
  end;
  // Модели, скачанные из настроек, установщик не записывал. Они большие, поэтому спрашиваем.
  if (Step = usPostUninstall) and DirExists(ExpandConstant('{app}\models')) and not UninstallSilent then
    if MsgBox('Удалить папку с моделями?' + #13#10 + ExpandConstant('{app}\models'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
      DelTree(ExpandConstant('{app}\models'), True, True, True);
end;

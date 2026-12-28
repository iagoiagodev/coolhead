; Setup completo, para PC sem internet. Quem instala e atualiza o app é o Velopack; este arquivo leva
; o que o app precisa. Roda como usuário comum e não pede administrador: quem pede é o app,
; ao abrir, e aí ele liga o serviço que lê o PC.
; Não cria entrada de desinstalação, porque o Velopack já cria a dele. Montado por montar.ps1.

[Setup]
AppId=Coolhead
AppName=Coolhead
AppVersion={#Version}
AppPublisher=Coolhead
VersionInfoVersion={#Version}
WizardStyle=modern
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
MinVersion=10.0.17763
CreateAppDir=no
Uninstallable=no
DisableWelcomePage=no
SetupIconFile={#Icon}
OutputDir={#Output}
OutputBaseFilename=Coolhead-Setup
Compression=lzma2/fast

[Languages]
Name: "pt"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"

[Tasks]
Name: "leitura"; Description: "Ler FPS, saúde dos discos e temperatura do processador, com a permissão que o Windows pede ao abrir"

[Files]
; Já são comprimidos.
Source: "{#WebView}"; DestDir: "{tmp}"; DestName: "webview2.exe"; Flags: deleteafterinstall nocompression; Check: NeedsWebView
Source: "{#App}"; DestDir: "{tmp}"; DestName: "app.exe"; Flags: deleteafterinstall nocompression

[Run]
Filename: "{localappdata}\Coolhead\current\Coolhead.exe"; Description: "Abrir o Coolhead"; Flags: postinstall nowait skipifsilent; Check: AppInstalled

[Code]
const
  EVENT_MODIFY_STATE = 2;

var
  Failed: Boolean;

function OpenEvent(Access: LongWord; Inherit: BOOL; Name: String): LongWord;
  external 'OpenEventW@kernel32.dll stdcall';
function SetEvent(Event: LongWord): BOOL;
  external 'SetEvent@kernel32.dll stdcall';
function CloseHandle(Event: LongWord): BOOL;
  external 'CloseHandle@kernel32.dll stdcall';

{ Aberto como administrador, o Coolhead só fecha se ele mesmo quiser. }
procedure CloseAdminApp;
var
  Event: LongWord;
  I: Integer;
begin
  for I := 1 to 75 do begin
    Event := OpenEvent(EVENT_MODIFY_STATE, False, 'Local\local.pcmon.desktop-sair');
    if Event = 0 then
      Exit;
    if I = 1 then
      SetEvent(Event);
    CloseHandle(Event);
    Sleep(200);
  end;
end;

function HasWebView(Root: Integer): Boolean;
var
  Version: String;
begin
  Result := RegQueryStringValue(Root, 'SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', 'pv', Version)
    and (Version <> '') and (Version <> '0.0.0.0');
end;

function NeedsWebView: Boolean;
begin
  Result := not HasWebView(HKLM32) and not HasWebView(HKCU);
end;

function AppInstalled: Boolean;
begin
  Result := not Failed;
end;

procedure Fail(Text: String);
begin
  Failed := True;
  Log(Text);
  SuppressibleMsgBox(Text, mbError, MB_OK, IDOK);
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Code: Integer;
begin
  if CurStep <> ssPostInstall then
    Exit;

  if NeedsWebView then begin
    WizardForm.StatusLabel.Caption := 'Instalando o WebView2, da Microsoft...';
    if not Exec(ExpandConstant('{tmp}\webview2.exe'), '/silent /install', '', SW_HIDE, ewWaitUntilTerminated, Code) or NeedsWebView then begin
      Fail(Format('O WebView2 não instalou (código %d). O Coolhead precisa dele para abrir.', [Code]));
      Exit;
    end;
  end;

  WizardForm.StatusLabel.Caption := 'Instalando o Coolhead...';
  CloseAdminApp;
  if not Exec(ExpandConstant('{tmp}\app.exe'), '--silent', '', SW_HIDE, ewWaitUntilTerminated, Code) or (Code <> 0)
    or not FileExists(ExpandConstant('{localappdata}\Coolhead\current\Coolhead.exe')) then begin
    Fail(Format('O Coolhead não instalou (código %d).', [Code]));
    Exit;
  end;

  { O app liga a leitura quando abre com a permissão, e respeita quem desmarcou. }
  if WizardIsTaskSelected('leitura') then
    Code := 1
  else
    Code := 0;
  RegWriteDWordValue(HKCU, 'Software\Coolhead', 'Leitura', Code);
end;

function GetCustomSetupExitCode: Integer;
begin
  if Failed then Result := 20 else Result := 0;
end;

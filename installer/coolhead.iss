; Setup completo, para PC sem internet. Quem instala e atualiza o app é o Velopack; este arquivo leva
; o que o app precisa. Roda como usuário comum: só a leitura do processador pede administrador.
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
Name: "cpu"; Description: "Ler temperatura e consumo do processador (o Windows vai pedir permissão)"; Check: IsAmd

[Files]
; Já são comprimidos.
Source: "{#WebView}"; DestDir: "{tmp}"; DestName: "webview2.exe"; Flags: deleteafterinstall nocompression; Check: NeedsWebView
Source: "{#App}"; DestDir: "{tmp}"; DestName: "app.exe"; Flags: deleteafterinstall nocompression

[Run]
Filename: "{localappdata}\Coolhead\current\Coolhead.exe"; Description: "Abrir o Coolhead"; Flags: postinstall nowait skipifsilent; Check: AppInstalled

[Code]
var
  Failed: Boolean;

function IsAmd: Boolean;
var
  Vendor: String;
begin
  Result := RegQueryStringValue(HKLM, 'HARDWARE\DESCRIPTION\System\CentralProcessor\0', 'VendorIdentifier', Vendor)
    and (Vendor = 'AuthenticAMD');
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
  if not Exec(ExpandConstant('{tmp}\app.exe'), '--silent', '', SW_HIDE, ewWaitUntilTerminated, Code) or (Code <> 0)
    or not FileExists(ExpandConstant('{localappdata}\Coolhead\current\Coolhead.exe')) then begin
    Fail(Format('O Coolhead não instalou (código %d).', [Code]));
    Exit;
  end;

  if WizardIsTaskSelected('cpu') then begin
    WizardForm.StatusLabel.Caption := 'Ligando a leitura do processador...';
    if not ShellExec('runas', ExpandConstant('{localappdata}\Coolhead\current\coolhead-sensores.exe'), 'ligar', '', SW_HIDE, ewWaitUntilTerminated, Code) or (Code <> 0) then begin
      Log(Format('Leitura do processador desligada (código %d).', [Code]));
      SuppressibleMsgBox('O Coolhead está instalado, mas sem a temperatura do processador. Para ligar depois, abra o Coolhead e clique em "Ligar leitura".', mbInformation, MB_OK, IDOK);
    end;
  end;
end;

function GetCustomSetupExitCode: Integer;
begin
  if Failed then Result := 20 else Result := 0;
end;

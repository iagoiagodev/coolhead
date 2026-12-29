# Instala, abre, atualiza e desinstala o Coolhead de verdade. SÓ para máquina descartável: remove o WebView2 antes.
param([Parameter(Mandatory)][string]$Setup, [string]$Out = 'resultado')
$ErrorActionPreference = 'Stop'
if (-not $env:GITHUB_ACTIONS) { throw 'só roda numa máquina descartável do GitHub Actions' }
New-Item -ItemType Directory $Out -Force | Out-Null
$Setup = (Resolve-Path $Setup).Path
$Out = (Resolve-Path $Out).Path
$base = "$env:LOCALAPPDATA\Coolhead"
$current = "$base\current"
$service = "$env:ProgramFiles\Coolhead"
$script:bad = 0

function Test-Step([string]$What, [bool]$Ok, [string]$Detail = '') {
    if (-not $Ok) { $script:bad++ }
    $line = '{0}  {1}  {2}' -f $(if ($Ok) { 'ok   ' } else { 'FALHA' }), $What, $Detail
    Write-Host $line
    Add-Content "$Out\resumo.txt" $line -Encoding utf8
}
function Wait-Until([scriptblock]$Check, [int]$Seconds = 60) {
    for ($i = 0; $i -lt $Seconds * 2; $i++) { if (& $Check) { return $true }; Start-Sleep -Milliseconds 500 }
    $false
}
function Invoke-Limited([string]$File, [string[]]$Arguments, [int]$Seconds) {
    $process = Start-Process $File $Arguments -PassThru
    $null = $process.Handle
    if (-not $process.WaitForExit($Seconds * 1000)) { Stop-Process $process -Force; return 'travou' }
    $process.ExitCode
}
function Get-WebView {
    'HKLM:\SOFTWARE\WOW6432Node', 'HKCU:\SOFTWARE' |
        ForEach-Object { (Get-ItemProperty "$_\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" -ErrorAction Ignore).pv } |
        Where-Object { $_ -and $_ -ne '0.0.0.0' } | Select-Object -First 1
}
function Get-Entry { Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\*' -ErrorAction Ignore | Where-Object DisplayName -eq 'Coolhead' }
function Save-Screen([string]$Name) {
    Add-Type -AssemblyName System.Windows.Forms, System.Drawing
    $area = [Windows.Forms.SystemInformation]::VirtualScreen
    $image = New-Object Drawing.Bitmap $area.Width, $area.Height
    [Drawing.Graphics]::FromImage($image).CopyFromScreen($area.Location, [Drawing.Point]::Empty, $area.Size)
    $image.Save("$Out\$Name.png")
}
# Aberto de verdade é ter janela e a parte visual rodando.
function Test-Open([string]$When) {
    $ok = Wait-Until { (Get-Process Coolhead -ErrorAction Ignore | Where-Object MainWindowHandle -ne 0) -and (Get-Process msedgewebview2 -ErrorAction Ignore) } 60
    Start-Sleep 8
    $alive = @(Get-Process Coolhead -ErrorAction Ignore).Count
    Test-Step "abre $When" ($ok -and $alive -gt 0) "processos: $alive"
    Save-Screen "aberto-$($When -replace '\W+', '-')"
}
function Close-App {
    Get-Process Coolhead -ErrorAction Ignore | ForEach-Object { [void]$_.CloseMainWindow() }
    Test-Step 'fecha' (Wait-Until { -not (Get-Process Coolhead -ErrorAction Ignore) } 20)
}

(Get-CimInstance Win32_OperatingSystem).Caption, (Get-CimInstance Win32_Processor).Name | Tee-Object "$Out\maquina.txt"

# PC sem WebView2, o caso em que o setup precisa trazer o dele.
$old = Get-ChildItem "${env:ProgramFiles(x86)}\Microsoft\EdgeWebView\Application\*\Installer\setup.exe" -ErrorAction Ignore | Select-Object -First 1
if ($old) { $null = Invoke-Limited $old.FullName '--uninstall', '--msedgewebview', '--system-level', '--force-uninstall' 90 }
$without = -not (Get-WebView)
Write-Host "sem WebView2 antes de instalar: $without"
Add-Content "$Out\maquina.txt" "sem WebView2 antes de instalar: $without"

$code = Invoke-Limited $Setup '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', "/LOG=`"$Out\setup.log`"" 420
Test-Step 'instala' ($code -eq 0) "código $code"
Test-Step 'WebView2' ([bool](Get-WebView)) (Get-WebView)
foreach ($file in 'Coolhead.exe', 'coolhead-sensores.exe', 'coolhead_ingame.dll', 'coolhead-mcp.exe', 'coolhead-ajustes.exe', 'PawnIO_setup.exe', 'presentmon', 'licencas\Bibliotecas.txt', 'licencas\LibreHardwareMonitor.txt') {
    Test-Step "arquivo $file" (Test-Path "$current\$file")
}
$entry = @(Get-Entry)
Test-Step 'uma entrada em Aplicativos instalados' ($entry.Count -eq 1) "versão $($entry.DisplayVersion)"
Test-Step 'o instalador não pede administrador: o serviço espera a primeira abertura' (-not (Get-Service CoolheadSensores -ErrorAction Ignore))
Test-Step 'guarda a escolha da leitura' ((Get-ItemProperty HKCU:\Software\Coolhead -ErrorAction Ignore).Leitura -eq 1)

Start-Process "$current\Coolhead.exe"
Test-Open 'instalado'
$null = Wait-Until { (Get-Service CoolheadSensores -ErrorAction Ignore).Status -eq 'Running' -and -not (Get-ChildItem $service -File | Where-Object Name -notin 'coolhead-sensores.exe', 'PresentMon-2.6.1-x64.exe') } 60
$maker = @((Get-CimInstance Win32_Processor).Manufacturer)[0]
$sensors = Get-Service CoolheadSensores -ErrorAction Ignore
Test-Step 'serviço dos sensores liga sozinho' ($sensors -and $sensors.Status -eq 'Running') "$($sensors.Status)"
foreach ($file in 'coolhead-sensores.exe', 'PresentMon-2.6.1-x64.exe') { Test-Step "arquivo do serviço $file" (Test-Path "$service\$file") }
Test-Step 'nenhuma cópia de instalação sobrando' (-not (Get-ChildItem $service -File | Where-Object Name -notin 'coolhead-sensores.exe', 'PresentMon-2.6.1-x64.exe'))
# O PawnIO só serve aos processadores que o Coolhead sabe ler.
$driver = Test-Path 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO'
# Numa máquina virtual, um Intel pode não ter o sensor, e aí o driver não entra.
if ($maker -in 'AuthenticAMD', 'GenuineIntel') { Write-Host "$maker, com PawnIO: $driver" } else { Test-Step 'processador sem leitura: sem PawnIO' (-not $driver) }

# A ligação com a IA: responder ao cumprimento já prova que o programa roda aqui.
$hello = '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"teste","version":"1"}}}'
$answer = $hello | & "$current\coolhead-mcp.exe" | Select-Object -First 1
Test-Step 'ligação com a IA responde' ("$answer" -match '"serverInfo"')
Close-App

# O Windows Server não tem ponto de restauração: o programa dos ajustes tem de dizer isso e parar.
$answers = 'aplicar', 'aplicar HKLM', 'aplicar placa-energia=100000', 'voltar placa-clock=livre',
    'aplicar placa-nucleo=45 vigia=4', 'aplicar placa-ventoinha=60 vigia=4', 'voltar placa-nucleo=livre', 'voltar placa-ventoinha=livre',
    'aplicar placa-energia=100000 placa-nucleo=45 vigia=4', 'provar 1' |
    ForEach-Object { Invoke-Limited "$current\coolhead-ajustes.exe" $_ 120 }
Test-Step 'ajustes: sem ponto de restauração, para' ($answers[0] -eq 11) "código $($answers[0])"
Test-Step 'ajustes: ordem fora da lista recusada' ($answers[1] -eq 2) "código $($answers[1])"
Test-Step 'ajustes: energia sem ponto de restauração e teto sem placa NVIDIA param' ("$($answers[2..3])" -eq '11 13') "códigos $($answers[2..3])"
Test-Step 'ajustes: clock a mais e ventoinha continuam recusados' ("$($answers[4..9])" -eq '2 2 2 2 2 2') "códigos $($answers[4..9])"

# Atualização: o mesmo app, com número seguinte.
$version = [version]$entry[0].DisplayVersion
$next = "$($version.Major).$($version.Minor).$($version.Build + 1)"
dotnet tool install -g vpk --version 1.2.161 | Out-Null
$env:PATH += ";$env:USERPROFILE\.dotnet\tools"
$copy = "$env:RUNNER_TEMP\copia"
Copy-Item $current $copy -Recurse
Remove-Item "$copy\sq.version", "$copy\Squirrel.exe" -ErrorAction Ignore
vpk pack --runtime win-x64 --packId Coolhead --packTitle Coolhead --packAuthors Coolhead --packVersion $next --packDir $copy --mainExe Coolhead.exe --outputDir "$env:RUNNER_TEMP\novo" | Out-File "$Out\vpk.log"
$package = Get-ChildItem "$env:RUNNER_TEMP\novo\*-full.nupkg" | Select-Object -First 1
$code = Invoke-Limited "$base\Update.exe" 'apply', '--silent', '--package', "`"$($package.FullName)`"" 120
$entry = @(Get-Entry)
Test-Step "atualiza para $next" ($code -eq 0 -and $entry.Count -eq 1 -and $entry[0].DisplayVersion -eq $next) "código $code, versão $($entry.DisplayVersion)"
if (-not (Get-Process Coolhead -ErrorAction Ignore)) { Start-Process "$current\Coolhead.exe" }
Test-Open 'atualizado'
Close-App

$code = Invoke-Limited "$base\Update.exe" '--uninstall', '--silent' 120
Test-Step 'desinstala' ($code -eq 0) "código $code"
Test-Step 'sem entrada sobrando' (Wait-Until { -not (Get-Entry) } 30)
Test-Step 'sem programa sobrando' (Wait-Until { -not (Test-Path "$current\Coolhead.exe") } 30)
Test-Step 'sem serviço sobrando' (Wait-Until { -not (Get-Service CoolheadSensores -ErrorAction Ignore) } 60)
Test-Step 'sem arquivos do serviço' (Wait-Until { -not (Test-Path "$service\coolhead-sensores.exe") -and -not (Test-Path "$service\PresentMon-2.6.1-x64.exe") } 30)
Test-Step 'sem PresentMon rodando' (-not (Get-Process 'PresentMon*' -ErrorAction Ignore))
Test-Step 'sem atalho' (-not (Get-ChildItem "$env:APPDATA\Microsoft\Windows\Start Menu", "$env:USERPROFILE\Desktop" -Recurse -Filter 'Coolhead*.lnk' -ErrorAction Ignore))
if ($env:GITHUB_STEP_SUMMARY) { '```', (Get-Content "$Out\resumo.txt" -Encoding utf8), '```' | Out-File $env:GITHUB_STEP_SUMMARY -Encoding utf8 }
if ($script:bad) { throw "$($script:bad) verificações falharam" }

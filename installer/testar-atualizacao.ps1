# Instala uma versão publicada e espera ela se atualizar sozinha pelo GitHub. SÓ para máquina descartável.
param([Parameter(Mandatory)][string]$Setup, [Parameter(Mandatory)][string]$Expected, [string]$Out = 'resultado')
$ErrorActionPreference = 'Stop'
if (-not $env:GITHUB_ACTIONS) { throw 'só roda numa máquina descartável do GitHub Actions' }
New-Item -ItemType Directory $Out -Force | Out-Null
$base = "$env:LOCALAPPDATA\Coolhead"
$app = "$base\current\Coolhead.exe"
function Get-Installed { ([xml](Get-Content "$base\current\sq.version" -Raw)).package.metadata.version }
function Wait-Until([scriptblock]$Check, [int]$Seconds) {
    for ($i = 0; $i -lt $Seconds; $i++) { if (& $Check) { return $true }; Start-Sleep 1 }
    $false
}
function Write-Result([string]$Line) {
    Write-Host $Line
    Add-Content "$Out\resumo.txt" $Line -Encoding utf8
    if ($env:GITHUB_STEP_SUMMARY) { Add-Content $env:GITHUB_STEP_SUMMARY $Line -Encoding utf8 }
}

$process = Start-Process $Setup '/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART' -PassThru
$null = $process.Handle
if (-not $process.WaitForExit(420000)) { throw 'o instalador travou' }
$old = Get-Installed
Write-Result "instalada: $old"
if ($old -eq $Expected) { throw 'a versão instalada já é a esperada, não há o que testar' }

Start-Process $app
$downloaded = Wait-Until { Test-Path "$base\packages\Coolhead-$Expected-full.nupkg" } 180
Write-Result "baixou a $Expected sozinho: $downloaded"
if (-not $downloaded) { throw 'não baixou a versão nova' }
Start-Sleep 5
Get-Process Coolhead | ForEach-Object { [void]$_.CloseMainWindow() }
if (-not (Wait-Until { -not (Get-Process Coolhead -ErrorAction Ignore) } 30)) { throw 'o app não fechou' }

# Quem ignora o aviso recebe a versão nova na próxima abertura.
Start-Process $app
$updated = Wait-Until { (Test-Path "$base\current\sq.version") -and (Get-Installed) -eq $Expected } 90
$open = Wait-Until { Get-Process Coolhead -ErrorAction Ignore | Where-Object MainWindowHandle -ne 0 } 60
Write-Result "na abertura seguinte: versão $(Get-Installed), aberto: $open"
Start-Sleep 8
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$area = [Windows.Forms.SystemInformation]::VirtualScreen
$image = New-Object Drawing.Bitmap $area.Width, $area.Height
[Drawing.Graphics]::FromImage($image).CopyFromScreen($area.Location, [Drawing.Point]::Empty, $area.Size)
$image.Save("$((Resolve-Path $Out).Path)\atualizado.png")
if (-not ($updated -and $open)) { throw 'não atualizou' }

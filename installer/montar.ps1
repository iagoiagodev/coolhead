# Monta o instalador completo em target\instalador, ou em target\<Folder>. Não publica nada.
# Precisa de: Rust, Node, vpk 1.2.161 e Inno Setup 6.
param([string]$Version, [int]$Jobs = 6, [switch]$SkipBuild, [string]$Folder = 'instalador')
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$out = "$root\target\$Folder"
$pre = "$root\target\prerequisitos"
$bin = "$root\target\release"
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:USERPROFILE\.dotnet\tools;$env:PATH"
if (-not $Version) { $Version = [regex]::Match([IO.File]::ReadAllText("$root\Cargo.toml"), '(?m)^version = "(.+)"').Groups[1].Value }

function Invoke-Tool([string]$Command) {
    cmd /c "$Command 2>&1 <nul"
    if ($LASTEXITCODE) { throw "falhou ($LASTEXITCODE): $Command" }
}

# O arquivo só entra no pacote com a assinatura de quem fez.
function Get-Signed([string]$Url, [string]$File, [string]$Signer, [string]$Hash) {
    if (-not (Test-Path $File)) {
        New-Item -ItemType Directory (Split-Path $File) -Force | Out-Null
        Invoke-Tool "curl.exe -fsSL --retry 3 -o `"$File`" `"$Url`""
    }
    $signature = Get-AuthenticodeSignature $File
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch $Signer) { throw "assinatura errada: $File" }
    if ($Hash -and (Get-FileHash $File).Hash -ne $Hash) { throw "arquivo diferente do conhecido: $File" }
}

Get-Signed 'https://github.com/namazso/PawnIO.Setup/releases/download/2.2.0/PawnIO_setup.exe' "$pre\pawnio\PawnIO_setup.exe" '.' '1F519A22E47187F70A1379A48CA604981C4FCF694F4E65B734AAA74A9FBA3032'
Get-Signed 'https://go.microsoft.com/fwlink/?linkid=2124701' "$pre\webview2\WebView2-x64.exe" 'O=Microsoft Corporation' ''

Set-Location $root
if (-not $SkipBuild) {
    Push-Location app
    Invoke-Tool 'npm run build'
    Pop-Location
    Remove-Item Env:CARGO_TARGET_DIR -ErrorAction SilentlyContinue
    # Sem isto, os programas levariam o nome da pasta de quem compilou.
    $cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { "$env:USERPROFILE\.cargo" }
    $short = (New-Object -ComObject Scripting.FileSystemObject).GetFolder($cargo).ShortPath
    $flags = "$out-flags.toml"
    $remap = foreach ($pair in "$cargo=cargo", "$short=cargo", "$root=coolhead", "$env:USERPROFILE=home") { "'--remap-path-prefix=$pair'" }
    [IO.File]::WriteAllText($flags, "[target.x86_64-pc-windows-msvc]`nrustflags = [$($remap -join ', ')]`n")
    $env:CFLAGS = "/d1trimfile:$short\ /d1trimfile:$cargo\"
    $build = "cargo build --config `"$flags`" --release --locked -j $Jobs"
    # O app leva o SHA-256 dos programas que abre como administrador: eles saem primeiro.
    Invoke-Tool "$build -p pcmon-service -p pcmon-tweaks"
    $env:COOLHEAD_SERVICE_HASH = (Get-FileHash "$bin\coolhead-sensores.exe").Hash
    $env:COOLHEAD_TWEAKS_HASH = (Get-FileHash "$bin\coolhead-ajustes.exe").Hash
    Invoke-Tool "$build -p pcmon-app -p pcmon-ingame -p pcmon-mcp --features tauri/custom-protocol"
    Remove-Item Env:COOLHEAD_SERVICE_HASH, Env:COOLHEAD_TWEAKS_HASH
}
$known = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes("$bin\pcmon-app.exe"))
foreach ($exe in 'coolhead-sensores.exe', 'coolhead-ajustes.exe') {
    if (-not $known.Contains((Get-FileHash "$bin\$exe").Hash)) { throw "o app não conhece o $exe deste pacote" }
}
foreach ($exe in 'pcmon-app.exe', 'coolhead-sensores.exe', 'coolhead_ingame.dll', 'coolhead-mcp.exe', 'coolhead-ajustes.exe') {
    $text = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes("$bin\$exe"))
    if ($text -match '(?i)[a-z]:[\\/]+Users[\\/]+(?!Public)\w') { throw "$exe leva o caminho da pasta de quem compilou" }
    if ($text -match '(?i)(vcruntime|msvcp)\d+\w*\.dll') { throw "$exe ainda pede o Visual C++" }
}

$pack = "$out\app"
if (Test-Path $out) { Remove-Item $out -Recurse -Force }
New-Item -ItemType Directory "$pack\presentmon", "$pack\licencas" -Force | Out-Null
Copy-Item "$bin\pcmon-app.exe" "$pack\Coolhead.exe"
Copy-Item "$bin\coolhead-sensores.exe", "$bin\coolhead_ingame.dll", "$bin\coolhead-mcp.exe", "$bin\coolhead-ajustes.exe", "$pre\pawnio\PawnIO_setup.exe" $pack
Copy-Item third_party\presentmon\* "$pack\presentmon"
Copy-Item LICENSE "$pack\licencas\Coolhead.txt"
Copy-Item third_party\figtree\OFL.txt "$pack\licencas\Figtree.txt"
Copy-Item third_party\adlx\LICENSE "$pack\licencas\AMD-ADLX.txt"
Copy-Item third_party\level-zero\LICENSE "$pack\licencas\Intel-Level-Zero.txt"
Copy-Item third_party\librehardwaremonitor\LICENSE "$pack\licencas\LibreHardwareMonitor.txt"
Copy-Item third_party\librehardwaremonitor\ORIGEM.md "$pack\licencas\LibreHardwareMonitor-origem.txt"
Copy-Item crates\pcmon-core\pawnio\COPYING "$pack\licencas\PawnIO-modulo.txt"
Copy-Item crates\pcmon-core\pawnio\ORIGEM.md "$pack\licencas\PawnIO-modulo-origem.txt"

# Licenças das bibliotecas que entram nos programas.
$meta = cargo metadata --format-version 1 --locked --filter-platform x86_64-pc-windows-msvc | Out-String | ConvertFrom-Json
$used = @{}
$meta.resolve.nodes | ForEach-Object { $used[$_.id] = $true }
$items = @($meta.packages | Where-Object { $_.source -and $used[$_.id] } | Sort-Object name |
        ForEach-Object { [pscustomobject]@{ Name = "$($_.name) $($_.version)"; License = $_.license; Path = Split-Path $_.manifest_path } })
foreach ($name in 'react', 'react-dom', 'scheduler', '@tauri-apps\api') {
    $items += [pscustomobject]@{ Name = $name; License = (Get-Content "app\node_modules\$name\package.json" -Raw | ConvertFrom-Json).license; Path = "$root\app\node_modules\$name" }
}
$text = New-Object Text.StringBuilder
foreach ($item in $items) {
    [void]$text.AppendLine("===== $($item.Name) ($($item.License))")
    Get-ChildItem $item.Path -File | Where-Object Name -match '^(LICEN[SC]E|COPYING|NOTICE|COPYRIGHT)' |
        ForEach-Object { [void]$text.AppendLine([IO.File]::ReadAllText($_.FullName)) }
}
$minhook = ($items | Where-Object Name -like 'hudhook *').Path + '\vendor\minhook\LICENSE.txt'
[void]$text.AppendLine('===== MinHook (BSD-2-Clause)').AppendLine([IO.File]::ReadAllText($minhook))
[IO.File]::WriteAllText("$pack\licencas\Bibliotecas.txt", $text, [Text.UTF8Encoding]::new($true))

$icon = "$root\app\src-tauri\icons\icon.ico"
Invoke-Tool "vpk pack --runtime win-x64 --packId Coolhead --packTitle Coolhead --packAuthors Coolhead --packVersion $Version --packDir `"$pack`" --mainExe Coolhead.exe --icon `"$icon`" --outputDir `"$out\velopack`""

$iscc = "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" | Where-Object { Test-Path $_ } | Select-Object -First 1
& $iscc /Qp "/DVersion=$Version" "/DOutput=$out" "/DIcon=$icon" "/DApp=$out\velopack\Coolhead-win-Setup.exe" "/DWebView=$pre\webview2\WebView2-x64.exe" installer\coolhead.iss
if ($LASTEXITCODE) { throw 'o Inno Setup falhou' }
Get-ChildItem $out -Recurse -File -Include *.exe, *.nupkg | ForEach-Object { '{0,7:n1} MB  {1}' -f ($_.Length / 1MB), $_.FullName }

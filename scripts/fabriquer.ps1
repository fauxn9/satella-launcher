# Fabrique une version de Satella Launcher, prête pour publier.ps1.
#
#   .\scripts\fabriquer.ps1 -Avant <dossier de la version d'avant> -Sortie <dossier neuf> [-LanceurSeul]
#
# Compile nos programmes et reprend le reste dans la version d'avant : les
# fichiers des éditeurs et larp_hal.dll. Avec -LanceurSeul, le moteur et les
# outils sont repris aussi : la mise à jour ne reconvertit alors rien chez les
# gens. Le numéro de version est celui de launcher/apps/larp-launcher/Cargo.toml ;
# launcher/Cargo.lock et la première ligne de README.txt doivent porter le même.
#
# Le cache de shaders porte l'empreinte du traducteur. Quand elle change, les shaders
# déjà faits chez les gens ne servent plus : leur launcher le leur dit, ouvre un cache
# neuf avec les mêmes listes, et propose d'effacer l'ancien dans Outils.
param(
    [Parameter(Mandatory)][string]$Avant,
    [Parameter(Mandatory)][string]$Sortie,
    [switch]$LanceurSeul
)
$ErrorActionPreference = 'Stop'
$source = Split-Path $PSScriptRoot -Parent
$Avant = (Resolve-Path -LiteralPath $Avant).Path
$Sortie = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($Sortie)
$sansBom = New-Object Text.UTF8Encoding $false

function Get-Empreinte([string]$fichier) {
    (Get-FileHash -LiteralPath $fichier -Algorithm SHA256).Hash.ToLowerInvariant()
}

# 1. Avant de compiler : le numéro, la source et la version d'avant.
if (Test-Path -LiteralPath $Sortie) { throw "$Sortie existe déjà." }
if (& git -C $source status --porcelain) { throw 'La source a des changements non enregistrés.' }
$commit = & git -C $source rev-parse HEAD
$fiche = [IO.File]::ReadAllText((Join-Path $source 'launcher\apps\larp-launcher\Cargo.toml'))
if ($fiche -notmatch '(?m)^version\s*=\s*"(\d+\.\d+\.\d+)"') { throw 'Numéro de version introuvable dans Cargo.toml.' }
$version = $Matches[1]
$titre = Get-Content -LiteralPath (Join-Path $source 'launcher\distribution\README.txt') -TotalCount 1 -Encoding UTF8
if ($titre -ne "SATELLA LAUNCHER $version") { throw "README.txt annonce « $titre », Cargo.toml dit $version." }
$verrou = [IO.File]::ReadAllText((Join-Path $source 'launcher\Cargo.lock'))
if ($verrou -notmatch "(?m)^name = ""larp-launcher""\r?\nversion = ""$([regex]::Escape($version))""") { throw "launcher\Cargo.lock : mets aussi $version sous « larp-launcher »." }
$manifeste = Get-Content -LiteralPath (Join-Path $Avant 'release-manifest.json') -Raw -Encoding UTF8 | ConvertFrom-Json
foreach ($f in $manifeste.files.PSObject.Properties) {
    if ((Get-Empreinte (Join-Path $Avant $f.Name)) -ne $f.Value.sha256) { throw "Version d'avant abîmée : $($f.Name)" }
}

# 2. La compilation, sans laisser de chemin de ce PC dans les programmes.
$env:PATH = "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.0.26100.0\x64;$env:PATH"
$cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
Push-Location $source
$rust = & rustc --print sysroot
Pop-Location
# La dernière règle qui convient l'emporte : du plus large au plus précis.
$anonyme = @("--remap-path-prefix=$env:USERPROFILE=/home", "--remap-path-prefix=$rust=/rust")
$anonyme += @(Get-ChildItem -LiteralPath (Join-Path $cargo 'registry\src') -Directory | ForEach-Object { "--remap-path-prefix=$($_.FullName)=/cargo" })
$anonyme += "--remap-path-prefix=$source=/satella", '-C', 'link-arg=/PDBALTPATH:%_PDB%'
function Invoke-Cargo([string]$ou, [string]$option, [string[]]$quoi) {
    Push-Location (Join-Path $source $ou)
    $env:CARGO_ENCODED_RUSTFLAGS = (@('-C', $option) + $anonyme) -join [char]0x1f
    try {
        & cargo build --locked --message-format=json-render-diagnostics @quoi | ForEach-Object {
            if ($_ -match '"build-script-executed"' -and $_ -match 'larp-shader-abi[#@]') { $script:traducteur = ($_ | ConvertFrom-Json).out_dir }
        }
        if ($LASTEXITCODE -ne 0) { throw "La compilation a échoué : $ou $quoi" }
    } finally { Remove-Item Env:CARGO_ENCODED_RUSTFLAGS; Pop-Location }
}
function Get-NomDuCache([string]$dossier) {
    $lignes = @(Get-Content -LiteralPath (Join-Path $dossier 'translator_digest.rs') -Encoding UTF8 | Where-Object { $_ -match '^pub const (DATA|TRANSLATOR|PC_ABI)_DIGEST:' })
    if ($lignes.Count -ne 3) { throw 'Empreinte du traducteur de shaders illisible.' }
    $sha = [Security.Cryptography.SHA256]::Create().ComputeHash([Text.Encoding]::UTF8.GetBytes($lignes -join "`n"))
    'satella-' + ([BitConverter]::ToString($sha, 0, 4) -replace '-').ToLowerInvariant()
}
$cible = 'x86_64-pc-windows-msvc'
$nous = [ordered]@{
    'README.txt'        = 'launcher\distribution\README.txt'
    'THIRD-PARTY.txt'   = 'packaging\frontier-launcher\THIRD-PARTY.txt'
    'larp-launcher.exe' = "launcher\target\$cible\release\larp-launcher.exe"
}
Invoke-Cargo 'launcher' 'target-feature=+crt-static' @('--release', '--target', $cible, '-p', 'larp-launcher')
if (-not $LanceurSeul) {
    foreach ($paquet in 'larp', 'larp-shader-baker') {
        Invoke-Cargo '.' 'target-cpu=x86-64-v3' @('--profile', 'dist', '--target', $cible, '-p', $paquet)
    }
    $nous['tools/larp_runtime.dll'] = "target\$cible\dist\larp_runtime.dll"
    $nous['tools/larp-shader-baker.exe'] = "target\$cible\dist\larp-shader-baker.exe"
    foreach ($outil in 'larp-convert', 'larp-baker', 'scarlett-gut') {
        Invoke-Cargo "tools\$outil" 'target-feature=+crt-static' @('--release')
        $nous["tools/$outil.exe"] = "tools\$outil\target\release\$outil.exe"
    }
}

# 3. Rien de personnel dedans : ni le nom du compte Windows, ni un chemin.
$mots = @("\$env:USERNAME\", "/$env:USERNAME/", $source, ($source -replace '\\', '/'))
$mots += @($mots | ForEach-Object { $_.ToCharArray() -join "`0" })
foreach ($f in $nous.Keys) {
    $texte = [Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes((Join-Path $source $nous[$f])))
    foreach ($mot in $mots) {
        if ($texte.IndexOf($mot, [StringComparison]::OrdinalIgnoreCase) -ge 0) { throw "$f contient « $($mot -replace "`0", '') »." }
    }
}

# 4. Le dossier à livrer et son manifeste.
Copy-Item -LiteralPath $Avant -Destination $Sortie -Recurse
$manifeste.version = $version
foreach ($f in $nous.Keys) {
    $but = Join-Path $Sortie $f
    Copy-Item -LiteralPath (Join-Path $source $nous[$f]) -Destination $but -Force
    $manifeste.files.$f = [pscustomobject]@{ sha256 = Get-Empreinte $but; size = (Get-Item -LiteralPath $but).Length }
}
$manifeste.components.launcher.commit = $commit
if (-not $LanceurSeul) {
    foreach ($c in 'runtime', 'shader_baker') { $manifeste.components.$c.commit = $commit }
    $manifeste.shader_cache_epoch = $manifeste.cache_version = Get-NomDuCache $script:traducteur
}
[IO.File]::WriteAllText((Join-Path $Sortie 'release-manifest.json'), (($manifeste | ConvertTo-Json -Depth 10) -replace "`r`n", "`n") + "`n", $sansBom)
Write-Host "Version $version prête dans $Sortie. Ensuite : scripts\publier.ps1."

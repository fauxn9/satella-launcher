# Publie une version de Satella Launcher.
#
#   .\scripts\publier.ps1 -Dossier <dossier prêt à livrer> -Notes <notes.md> [-Sortie <dossier>] [-Envoyer]
#
# Le dossier est celui que les gens auront : larp-launcher.exe, bin\, D3D12\,
# tools\, release-manifest.json... Le numéro de version est lu dans
# release-manifest.json. Sans -Envoyer, tout est préparé et vérifié, rien ne
# part. Avec -Envoyer, la source (branche main) et l'étiquette vX.Y.Z partent
# sur GitHub, puis les fichiers, et GitHub crée la version tout seul (voir
# .github/workflows/publier.yml). Les launchers la proposent ensuite au
# démarrage. Si le dépôt n'existe pas encore, la page pour le créer s'ouvre.
param(
    [Parameter(Mandatory)][string]$Dossier,
    [Parameter(Mandatory)][string]$Notes,
    [string]$Sortie = (Join-Path $env:TEMP 'satella-publication'),
    [string]$Depot = 'https://github.com/fauxn9/satella-launcher.git',
    [switch]$Envoyer
)
$ErrorActionPreference = 'Stop'
$source = Split-Path $PSScriptRoot -Parent
$Dossier = (Resolve-Path -LiteralPath $Dossier).Path
$Notes = (Resolve-Path -LiteralPath $Notes).Path

function Invoke-Git([string]$ou, [string[]]$quoi) {
    & git -C $ou @quoi
    if ($LASTEXITCODE -ne 0) { throw "git $($quoi -join ' ') a échoué" }
}
function Get-Empreinte([string]$fichier) {
    (Get-FileHash -LiteralPath $fichier -Algorithm SHA256).Hash.ToLowerInvariant()
}

# 1. Le dossier est-il complet, et sans rien de personnel ni du jeu ?
$manifeste = Get-Content -LiteralPath (Join-Path $Dossier 'release-manifest.json') -Raw -Encoding UTF8 | ConvertFrom-Json
$version = $manifeste.version -replace '^v', ''
if ($version -notmatch '^\d+\.\d+\.\d+$') { throw "Version illisible dans release-manifest.json : $version" }
$attendus = @($manifeste.files.PSObject.Properties | ForEach-Object { $_.Name -replace '\\', '/' }) + 'release-manifest.json'
$presents = @(Get-ChildItem -LiteralPath $Dossier -Recurse -File | ForEach-Object { $_.FullName.Substring($Dossier.Length + 1) -replace '\\', '/' })
$enTrop = @($presents | Where-Object { $attendus -notcontains $_ })
$absents = @($attendus | Where-Object { $presents -notcontains $_ })
if ($enTrop) { throw "Fichiers en trop dans le dossier (rien ne part) : $($enTrop -join ', ')" }
if ($absents) { throw "Fichiers absents : $($absents -join ', ')" }
foreach ($f in $manifeste.files.PSObject.Properties) {
    $attendu = if ($f.Value -is [string]) { $f.Value } else { $f.Value.sha256 }
    if ((Get-Empreinte (Join-Path $Dossier $f.Name)) -ne $attendu.ToLowerInvariant()) { throw "Fichier différent du manifeste : $($f.Name)" }
}
Write-Host "Version $version : $($presents.Count) fichiers, tous conformes au manifeste."

# 2. Le zip, son empreinte et ses morceaux.
$nom = "SatellaLauncher-v$version.zip"
$envoi = Join-Path $Sortie "v$version"
if (Test-Path -LiteralPath $envoi) { throw "$envoi existe déjà : efface-le ou change -Sortie." }
New-Item -ItemType Directory -Path $envoi | Out-Null
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
$zip = Join-Path $Sortie $nom
if (Test-Path -LiteralPath $zip) { Remove-Item -LiteralPath $zip }
$archive = [IO.Compression.ZipFile]::Open($zip, 'Create')
try {
    foreach ($f in ($presents | Sort-Object)) {
        [void][IO.Compression.ZipFileExtensions]::CreateEntryFromFile($archive, (Join-Path $Dossier $f), $f, 'Optimal')
    }
} finally { $archive.Dispose() }
$empreinte = Get-Empreinte $zip
$sansBom = New-Object Text.UTF8Encoding $false
[IO.File]::WriteAllText((Join-Path $envoi 'SHA256SUMS.txt'), "$empreinte  $nom`n", $sansBom)
[IO.File]::WriteAllText((Join-Path $envoi 'VERSION'), "$version`n", $sansBom)
[IO.File]::WriteAllText((Join-Path $envoi 'NOTES.md'), ([IO.File]::ReadAllText($Notes) -replace "`r`n", "`n"), $sansBom)
$lecture = [IO.File]::OpenRead($zip)
try {
    $bloc = New-Object byte[] (90MB)
    for ($n = 1; ($lu = $lecture.Read($bloc, 0, $bloc.Length)) -gt 0; $n++) {
        $morceau = [IO.File]::Create((Join-Path $envoi ('{0}.{1:d3}' -f $nom, $n)))
        try { $morceau.Write($bloc, 0, $lu) } finally { $morceau.Dispose() }
    }
} finally { $lecture.Dispose() }
New-Item -ItemType Directory -Path (Join-Path $envoi '.github\workflows') | Out-Null
$recette = [IO.File]::ReadAllText((Join-Path $source '.github\workflows\publier.yml')) -replace "`r`n", "`n"
[IO.File]::WriteAllText((Join-Path $envoi '.github\workflows\publier.yml'), $recette, $sansBom)
Write-Host "$nom : $([math]::Round((Get-Item -LiteralPath $zip).Length / 1MB)) Mo, SHA-256 $empreinte"

# 3. L'envoi.
if (-not $Envoyer) {
    Write-Host "Prêt dans $envoi. Rien n'est parti : relance avec -Envoyer."
    return
}
if (& git -C $source status --porcelain) { throw 'La source a des changements non enregistrés.' }
$adresses = @(& git -C $source log '--format=%ae%n%ce' HEAD | Sort-Object -Unique | Where-Object { $_ -notlike '*@users.noreply.github.com' -and $_ -notlike 'noreply@*' })
if ($adresses) { throw "Une adresse mail partirait en public avec l'historique : $($adresses -join ', ')" }

# Premier envoi : la page de création s'ouvre dans le navigateur, déjà remplie.
$page = $Depot -replace '\.git$', ''
function Test-Depot {
    try { (Invoke-WebRequest -Uri $page -Method Head -UseBasicParsing -TimeoutSec 15).StatusCode -eq 200 } catch { $false }
}
if (-not (Test-Depot)) {
    $qui, $quoi = ($page -split '/')[-2, -1]
    Start-Process "https://github.com/new?owner=$qui&name=$quoi&visibility=public"
    Write-Host "Le dépôt $page n'existe pas encore. Une page GitHub vient de s'ouvrir, déjà remplie :"
    Write-Host 'vérifie que « Public » est choisi, ne coche rien d''autre, et clique sur « Create repository ».'
    Write-Host 'La suite part toute seule dès que le dépôt existe.'
    $fin = (Get-Date).AddMinutes(30)
    while (-not (Test-Depot)) {
        if ((Get-Date) -gt $fin) { throw 'Toujours pas de dépôt après 30 minutes. Relance quand il existe.' }
        Start-Sleep -Seconds 5
    }
}
$auteur = @('-c', "user.name=$(& git -C $source log -1 --format=%an)", '-c', "user.email=$(& git -C $source log -1 --format=%ae)", '-c', 'core.hooksPath=/dev/null')
Invoke-Git $source @('push', $Depot, 'HEAD:refs/heads/main')
if (-not (& git -C $source tag --list "v$version")) { Invoke-Git $source ($auteur + @('tag', '-a', "v$version", '-m', "Satella Launcher $version")) }
Invoke-Git $source @('push', $Depot, "refs/tags/v$version")
Invoke-Git $envoi @('init', '-q', '-b', 'publication')
Invoke-Git $envoi @('-c', 'core.autocrlf=false', 'add', '-A')
Invoke-Git $envoi ($auteur + @('commit', '-q', '-m', "Fichiers de la version $version"))
Invoke-Git $envoi @('push', '--force', $Depot, 'HEAD:refs/heads/publication')
Write-Host "Envoyé. GitHub crée la version $version : $($Depot -replace '\.git$', '')/actions"

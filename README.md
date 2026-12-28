# Satella Launcher

Une version modifiée de [LarpMoreBetter](https://github.com/larp-more-better/larp-more-better) 0.9.1 : launcher en français, réglages prêts pour les petites cartes, et mises à jour depuis le launcher.

**[Télécharger la dernière version (Windows x64)](https://github.com/fauxn9/satella-launcher/releases/latest)** · [Ce qui change](MODIFICATIONS.md) · [Crédits](CREDITS.md) · [Licence GPL-3.0](LICENSE)

> **Aucun fichier de jeu n'est fourni, ni ici ni dans les téléchargements.** Il faut avoir les siens, obtenus légalement. Les demandes de fichiers ou de liens sont fermées sans réponse.

## Installer

1. Télécharge `SatellaLauncher-v….zip` dans la [dernière version](https://github.com/fauxn9/satella-launcher/releases/latest).
2. Décompresse-le dans un dossier neuf, sur un disque NTFS. Évite `Program Files` et les dossiers synchronisés (OneDrive).
3. Ouvre `larp-launcher.exe`. La préparation s'ouvre toute seule.
4. Choisis le dossier de tes fichiers, vérifie la place libre, puis lance la préparation. Elle se fait une seule fois : compte environ 70 Go, presque tout pour les textures. Tu peux la mettre en pause.
5. Quand c'est fini : **Jouer**.

La carte **LOW SPEC** est choisie d'office. Elle met tous les réglages graphiques d'un coup. Les autres cartes restent là si ton PC a de la marge.

### Windows affiche « Windows a protégé votre ordinateur »

C'est normal : le programme n'est pas signé (un certificat coûte cher). Avant de l'ouvrir, tu peux vérifier que ton fichier est bien celui d'ici. Dans PowerShell, à côté du zip :

```powershell
Get-FileHash .\SatellaLauncher-v1.0.0.zip -Algorithm SHA256
```

Le résultat doit être le même que dans `SHA256SUMS.txt`, sur la page de la version.

## Mises à jour

Au démarrage, le launcher regarde s'il y a une nouvelle version **dans ce dépôt**, et nulle part ailleurs. Il la télécharge, vérifie son SHA-256, puis l'installe quand tu cliques sur « Mettre à jour ». Tes réglages, tes sauvegardes et tes textures restent en place, et tu peux revenir à la version d'avant.

## Ce qu'il faut

- Windows 10 ou 11, 64 bits.
- Une carte graphique DirectX 12 avec un pilote récent.
- 16 Go de RAM conseillés.

Testé en jeu sur un seul PC : RTX 2060 6 Go, 16 Go de RAM, Windows 11, en 1080p. Sur une autre carte, ça devrait marcher comme LarpMoreBetter 0.9.1, mais personne ne l'a encore vérifié.

## Un souci ?

Ouvre un ticket [ici](https://github.com/fauxn9/satella-launcher/issues), pas chez LarpMoreBetter : ils n'ont rien à voir avec cette version. Le launcher sait préparer un rapport (**Outils > Rapport de bug**). Relis-le avant de l'envoyer.

## Compiler

Il faut Windows x64, les outils C++ de Visual Studio 2022, le SDK Windows 10.0.26100 et Rust (la version est dans [`rust-toolchain.toml`](rust-toolchain.toml)).

```powershell
git clone --recurse-submodules https://github.com/fauxn9/satella-launcher
cd satella-launcher

# Le moteur
$env:RUSTFLAGS = "-C target-cpu=x86-64-v3"
cargo build --profile dist --locked --target x86_64-pc-windows-msvc -p larp
Remove-Item Env:RUSTFLAGS

# Le launcher
cd launcher
cargo build --release --locked --target x86_64-pc-windows-msvc -p larp-launcher
```

Les outils de la préparation sont dans [`tools`](tools/) : `larp-convert`, `larp-baker`, `scarlett-gut` et `larp-hal` (celui-ci se fait avec `--features full-sga157` et un plan, voir [`EXTRA_DETOURS.md`](tools/larp-hal/EXTRA_DETOURS.md)). L'outil qui prépare les shaders se compile comme le moteur, avec `-p larp-shader-baker`.

Pour une version complète, [`scripts/fabriquer.ps1`](scripts/fabriquer.ps1) compile tout et monte le dossier à livrer en partant de la version d'avant, puis [`scripts/publier.ps1`](scripts/publier.ps1) l'envoie.

Les textes français du launcher sont dans [`launcher/locales/fr.tsv`](launcher/locales/fr.tsv) : une ligne par texte, l'anglais puis le français.

## Licence et crédits

Tout le code est sous [GPL-3.0-or-later](LICENSE), comme LarpMoreBetter et larp-frontier dont il vient. La source complète de chaque version est dans ce dépôt, au tag du même nom. Les auteurs sont dans [CREDITS.md](CREDITS.md), et les bibliothèques livrées telles quelles (Microsoft, NVIDIA, AMD, Intel, SDL) dans [THIRD-PARTY.txt](packaging/frontier-launcher/THIRD-PARTY.txt).

L'image animée du fond n'est pas sous cette licence : elle appartient à son auteur.

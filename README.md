<p align="center"><img src="launcher/apps/larp-launcher/assets/satella.png" width="110" alt=""></p>

<h1 align="center">Satella Launcher</h1>

<p align="center"><b>Français</b> · <a href="README.en.md">English</a></p>

<p align="center">
  Basé sur <a href="https://github.com/larp-more-better/larp-more-better">LarpMoreBetter</a> 0.9.1, avec plus de soixante optimisations et corrections dans le moteur.<br>
  En cinq langues, déjà réglé, et mis à jour depuis le launcher.
</p>

<p align="center">
  <b><a href="https://github.com/fauxn9/satella-launcher/releases/latest">Télécharger la dernière version (Windows x64)</a></b><br>
  <a href="MODIFICATIONS.md">Ce qui change</a> · <a href="CREDITS.md">Crédits</a> · <a href="LICENSE">Licence GPL-3.0</a> · <a href="https://discord.gg/2vpbcxqPAG">Discord</a>
</p>

![La page d'accueil du launcher : le bouton Jouer, l'état du PC et les cartes de qualité, avec LOW SPEC choisie](docs/images/accueil.png)

> **Aucun fichier de jeu n'est fourni, ni ici ni dans les téléchargements.** Il faut avoir les siens, obtenus légalement. Les demandes de fichiers ou de liens sont fermées sans réponse.

## Ce qu'il y a dedans

LarpMoreBetter est notre base. Par-dessus, on a retravaillé le moteur là où il perdait du temps.

### Nos grosses optimisations

- **Cinématiques et foules** : les visages et les corps des personnages restent dans la mémoire de la carte graphique. Avant, elle relisait toutes leurs données dans la RAM du PC à chaque image. Cette étape va 14 à 20 fois plus vite.
- **Gros blocages** : le chargement se réveille dès que le jeu attend une texture. Avant, tout pouvait se figer de 0,5 à 2 secondes.
- **Sable, boue et herbe** : le jeu relit les traces au sol sans arrêter le reste. Avant, il attendait à chaque image que la carte graphique ait fini tout son travail.
- **Objets du décor** : les programmes qui dessinent les objets travaillent par petits groupes, comme ta carte graphique, et ne font qu'une fois ce qui est pareil pour tout un objet. Les plus courants prennent un quart de temps en moins, avec la même image.
- **Lumière, brouillard, nuages et mer** : vingt-six calculs du jeu réécrits à la main pour une carte graphique de PC. Les trois plus gros, ceux de la lumière, prennent 32 à 42 % de temps en moins. Dès la 1.1.0, ils sont coupés d'office : pour les activer, mets « Remplacement de shaders » sur Auto dans la page Lancement.
- **Ray tracing** : le plan de la scène est refait quand les objets changent, au lieu d'être rafistolé. Un plan rafistolé pouvait rendre les rayons jusqu'à 10 fois plus lents.
- **Textures et décor** : ils arrivent à côté du dessin, et la carte graphique ne s'arrête plus pour les attendre.
- **Génération d'images FSR** : la recherche des mouvements est réécrite et prend un tiers de temps en moins. La voiture ne bave plus sur la route.
- **Mémoire** : environ 160 Mo rendus à la carte graphique, et moins de RAM gardée pour rien sur les PC de 16 Go.

### L'image

- **Textures floues** : la réserve de textures grandit tant que ton PC a de la place, et les textures redeviennent nettes plus tôt.
- **Objets lointains qui clignotent sur NVIDIA** : le pilote peut mélanger les données de deux objets, on l'en empêche. Cette correction est toute neuve : dis-nous si tu en vois encore.
- **Ta voiture** garde des textures nettes, stickers compris.
- **Lumière des pièces et des magasins** : elle ne monte et ne descend plus toute seule, et ne clignote plus autour des étagères.
- **Arbres** : le passage du modèle 3D à l'image plate est deux fois plus doux.
- **Lampes, vitres et photos** (dès la 1.1.0) : deux lampes ne se volent plus leurs ombres, une vitre devant l'eau n'est plus noire, et les photos du téléphone ne sont plus blanches à cause du flash.
- **Rien n'est sauté** (dès la 1.1.0) : un objet n'est plus laissé de côté pendant que son shader se compile, les calculs du jeu vont jusqu'au bout, et le ray tracing prend toute la scène.

### Le launcher

- **Cinq langues** (dès la 1.1.0) : français, anglais, portugais du Brésil, arabe et chinois. Il prend celle de Windows, et le bouton avec le globe, en bas de l'accueil, permet d'en changer.
- **Un nouveau look**, avec un fond animé qui s'arrête quand tu lances le jeu.
- **LOW SPEC choisi d'office** : tous les réglages graphiques sont déjà faits pour une petite carte. Les autres cartes de qualité restent là si ton PC a de la marge.
- **Mises à jour en un clic** : il te prévient quand une version sort ici.
- **Discord** : un bouton sur l'accueil ouvre notre serveur.

Les gains de temps sont mesurés hors du jeu, étape par étape, sur une RTX 2060. La liste complète, et comment couper chaque changement, est dans [MODIFICATIONS.md](MODIFICATIONS.md). Une partie de ces améliorations vient d'autres projets libres, adaptés ici : ils sont tous dans [CREDITS.md](CREDITS.md).

## Installer

1. Télécharge `SatellaLauncher-v….zip` dans la [dernière version](https://github.com/fauxn9/satella-launcher/releases/latest).
2. Décompresse-le dans un dossier neuf, sur un disque NTFS. Évite `Program Files` et les dossiers synchronisés (OneDrive).
3. Ouvre `larp-launcher.exe`. La préparation s'ouvre toute seule.
4. Choisis le dossier de tes fichiers, vérifie la place libre, puis lance la préparation. Elle se fait une seule fois : compte environ 70 Go, presque tout pour les textures. Tu peux la mettre en pause.
5. Quand c'est fini : **Jouer**.

### Windows affiche « Windows a protégé votre ordinateur »

C'est normal : le programme n'est pas signé (un certificat coûte cher). Avant de l'ouvrir, tu peux vérifier que ton fichier est bien celui d'ici. Dans PowerShell, à côté du zip :

```powershell
Get-FileHash .\SatellaLauncher-v*.zip -Algorithm SHA256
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

Ouvre un ticket [ici](https://github.com/fauxn9/satella-launcher/issues), pas chez LarpMoreBetter : ils n'ont rien à voir avec cette version. Le launcher sait préparer un rapport (**Outils > Rapport de bug**). Relis-le avant de l'envoyer. Pour une question, passe sur le [Discord](https://discord.gg/2vpbcxqPAG).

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

Les textes du launcher sont dans [`launcher/locales`](launcher/locales/), un fichier par langue : une ligne par texte, l'anglais puis la traduction. Le portugais, l'arabe et le chinois n'ont pas encore été relus par quelqu'un dont c'est la langue : si une phrase sonne faux, dis-le nous.

## Licence et crédits

Tout le code est sous [GPL-3.0-or-later](LICENSE), comme LarpMoreBetter et larp-frontier dont il vient. Plus loin encore, la base vient de VIctory (Marvisak), de XCL (ivall), et de larp / CNF (roystonfernz21, larpcity/larp). La source complète de chaque version est dans ce dépôt, au tag du même nom. Les auteurs sont dans [CREDITS.md](CREDITS.md), et les bibliothèques livrées telles quelles (Microsoft, NVIDIA, AMD, Intel, SDL) dans [THIRD-PARTY.txt](packaging/frontier-launcher/THIRD-PARTY.txt).

L'image animée du fond n'est pas sous cette licence : elle appartient à son auteur.

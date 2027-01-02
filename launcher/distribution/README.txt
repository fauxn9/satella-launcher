SATELLA LAUNCHER 1.1.0
Windows x64
(English below)

Version modifiée de LarpMoreBetter 0.9.1, datée du 01/01/2027.
Ce n'est pas la version officielle.
Source, versions et liste des changements :
https://github.com/fauxn9/satella-launcher

Aucun fichier de jeu n'est fourni. Il faut avoir les siens, obtenus légalement.


PREMIER LANCEMENT
Décompresse le zip dans un dossier neuf, sur un disque NTFS, puis ouvre
larp-launcher.exe. La préparation s'ouvre toute seule.
1. Choisis le dossier de tes fichiers.
2. Vérifie le dossier d'installation et la place libre (environ 70 Go), puis
   lance la préparation. Elle crée larp.exe dans le dossier d'installation.
3. Laisse-la finir les textures, puis appuie sur Jouer.
Les réglages s'ouvrent dès que la préparation est faite.

Windows peut dire « Windows a protégé votre ordinateur » : le programme n'est
pas signé. Pour vérifier ton zip, compare son SHA-256 à celui de
SHA256SUMS.txt, sur la page de la version.


LANGUE
Le launcher prend la langue de Windows : français, anglais, portugais du
Brésil, arabe ou chinois. Pour en changer, clique sur le bouton avec le globe,
en bas de l'accueil ou pendant la préparation.


RÉGLAGES
La carte LOW SPEC est choisie d'office : elle met tous les réglages graphiques
d'un coup, faits sur une RTX 2060 6 Go en 1080p. Les autres cartes sont dans
Graphismes. Tout reste modifiable, et Annuler revient sur le dernier
changement. Les réglages sont dans lmb.toml, à côté du launcher.


TEXTURES
Il faut tous les packs de textures (.txp) pour jouer. Le launcher dit combien
sont prêts. La préparation les fait une seule fois depuis tes fichiers. Tu
peux la mettre en pause et la reprendre : un pack fini n'est jamais refait.
Tu as déjà des packs ? Mets-les dans le dossier packs de cette installation,
avec leurs sous-dossiers. Ceux qui sont complets et qui vont avec tes fichiers
servent tels quels, seuls les autres sont faits.


MISES À JOUR
Au démarrage, le launcher regarde s'il y a une nouvelle version dans le dépôt
ci-dessus, et nulle part ailleurs. Clique sur Mettre à jour : il la
télécharge, vérifie son SHA-256, l'installe et se relance. Tes réglages, tes
sauvegardes et tes textures restent en place. Si le moteur a changé, la
préparation convertit à nouveau le jeu, sans refaire les textures.
Dans Outils, tu peux revenir à la version d'avant.


PRÉPARER LES SHADERS
Après ta première partie, Outils > Cache de shaders > Préparer les shaders
fabrique d'avance ce que le jeu ferait en jouant. Compte une bonne heure sur un
petit PC. Tu peux l'arrêter, il reprendra où il en était. À refaire après un
nouveau pilote, ou si tu déplaces le dossier.
Quand une mise à jour change les shaders, le launcher le dit et ouvre un cache
neuf. L'ancien ne sert plus : efface-le sur la même page, il prend de la place.


STEAM
Ferme Steam, puis choisis Ajouter à Steam sur l'accueil. Rouvre Steam et
lance le jeu depuis ta bibliothèque.


UN SOUCI
Outils > Rapport de bug fait un zip dans le dossier reports. Relis-le avant de
l'envoyer, puis ouvre un ticket :
https://github.com/fauxn9/satella-launcher/issues
Pour une question : https://discord.gg/2vpbcxqPAG
Ne demande pas d'aide à LarpMoreBetter pour cette version.


LICENCES
LICENSE : licence GPL-3.0-or-later du programme.
THIRD-PARTY.txt : bibliothèques livrées et crédits.


==============================================================================
ENGLISH
==============================================================================

A modified version of LarpMoreBetter 0.9.1, dated 2027-01-01.
This is not the official version.
Source, versions and list of changes:
https://github.com/fauxn9/satella-launcher

No game files are provided. You need your own, legally obtained.


FIRST START
Unzip into a new folder, on an NTFS drive, then open larp-launcher.exe. Native
Setup opens by itself.
1. Choose the folder with your files.
2. Check the install folder and the free space (about 70 GB), then start the
   setup. It makes larp.exe in the install folder.
3. Let it finish the textures, then press Play.
The settings open as soon as the setup is done.

Windows may say "Windows protected your PC": the program is not signed. To
check your zip, compare its SHA-256 with the one in SHA256SUMS.txt, on the
version's page.


LANGUAGE
The launcher follows the language of Windows: English, French, Brazilian
Portuguese, Arabic or Chinese. To change it, click the button with the globe,
at the bottom of Home or during setup.


SETTINGS
The LOW SPEC card is selected by default: it makes every graphics setting at
once, tuned on an RTX 2060 6 GB at 1080p. The other cards are in Graphics.
Everything can still be changed, and Undo takes back the last change. The
settings are in lmb.toml, next to the launcher.


TEXTURES
You need every texture pack (.txp) to play. The launcher says how many are
ready. Setup makes them only once, from your files. You can pause it and
resume it: a finished pack is never made again.
Do you have packs already? Put them in the packs folder of this install, with
their subfolders. Those that are complete and match your files are used as
they are, only the others are made.


UPDATES
When it starts, the launcher looks for a new version in the repository above,
and nowhere else. Click Update & Restart: it downloads it, checks its SHA-256,
installs it and opens again. Your settings, saves and textures stay in place.
If the engine has changed, setup converts the game again, without making the
textures again.
In Tools, you can go back to the version before.


PREPARE THE SHADERS
After your first session, Tools > Shader cache > Prepare Shaders makes ahead
of time what the game would make while you play. Expect a good hour on a small
PC. You can stop it, and it will resume where it was. Do it again after a new
driver, or if you move the folder.
When an update changes the shaders, the launcher says so and starts a new cache.
The old one is of no more use: delete it on the same page to free its space.


STEAM
Close Steam, then choose Add to Steam on Home. Open Steam again and start the
game from your library.


A PROBLEM
Tools > Bug report makes a zip in the reports folder. Read it before you send
it, then open an issue:
https://github.com/fauxn9/satella-launcher/issues
For a question: https://discord.gg/2vpbcxqPAG
Do not ask LarpMoreBetter for help with this version.


LICENSES
LICENSE: the program's GPL-3.0-or-later license.
THIRD-PARTY.txt: shipped libraries and credits.

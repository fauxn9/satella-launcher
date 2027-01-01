SATELLA LAUNCHER 1.0.1
Windows x64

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
Après ta première partie, Préparer les shaders (page Lancement, Cache de
shaders) fabrique d'avance ce que le jeu ferait en jouant. Compte une bonne
heure sur un petit PC. Tu peux l'arrêter, il reprendra où il en était. À
refaire après un nouveau pilote, ou si tu déplaces le dossier.


STEAM
Ferme Steam, puis choisis Ajouter à Steam sur l'accueil. Rouvre Steam et
lance le jeu depuis ta bibliothèque.


UN SOUCI
Outils > Rapport de bug fait un zip dans le dossier reports. Relis-le avant de
l'envoyer, puis ouvre un ticket :
https://github.com/fauxn9/satella-launcher/issues
Ne demande pas d'aide à LarpMoreBetter pour cette version.


LICENCES
LICENSE : licence GPL-3.0-or-later du programme.
THIRD-PARTY.txt : bibliothèques livrées et crédits.
